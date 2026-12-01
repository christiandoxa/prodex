use crate::{
    AppPaths, AppState, AppStateIoExt, COPILOT_RUNTIME_MODEL_CATALOG_FILE, KIRO_MODEL_CATALOG_FILE,
    ProfileProvider, parse_kiro_model_catalog_text, read_provider_model_catalog_text,
};
use prodex_cli::SubAgentReasoningEffort;
use prodex_mojo_core::rich::{CatalogModel, merge_catalog_ids};
use prodex_provider_core::{
    ModelCatalogScope, PROVIDER_IMPLEMENTATION_ORDER, ProviderId, ProviderModelChoice,
    provider_implementation_registry, provider_model_is_retired_in_scope,
    provider_model_reasoning_resolution, provider_model_reasoning_resolution_with_catalog,
    resolve_provider_model_choices, resolve_provider_snapshot_model_choices,
};
use serde_json::Value;
use std::path::PathBuf;

pub(crate) const OPENAI_MODEL_CACHE_FILE: &str = "models_cache.json";
pub(crate) const SUPER_CONFIGURED_MODEL_PROFILE_LIMIT: usize = 128;
pub(crate) const SUPER_CONFIGURED_MODEL_LIMIT: usize =
    prodex_provider_core::PROVIDER_MODEL_CATALOG_HARD_LIMIT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DynamicCatalogStatus {
    NoDynamicCatalog,
    Available,
    Degraded,
}

#[derive(Clone, Debug)]
pub(crate) struct EffectiveProviderModelCatalog {
    pub(crate) models: Vec<Value>,
    pub(crate) status: DynamicCatalogStatus,
    pub(crate) scope: ModelCatalogScope,
}

impl EffectiveProviderModelCatalog {
    pub(crate) fn model_ids(&self) -> Vec<String> {
        self.models
            .iter()
            .filter_map(catalog_entry_model_id)
            .map(str::to_string)
            .collect()
    }

    pub(crate) fn model_is_retired(&self, provider: ProviderId, model: &str) -> bool {
        provider_model_is_retired_in_scope(provider, model, self.scope)
    }

    pub(crate) fn choices(
        &self,
        provider: ProviderId,
        current_model: Option<&str>,
        discovered: &[String],
    ) -> Vec<ProviderModelChoice> {
        let choices = provider_model_choices_from_discovery(provider, discovered, current_model);
        choices
            .into_iter()
            .filter(|choice| {
                !matches!(choice,
            ProviderModelChoice::Model(model) if self.model_is_retired(provider, model))
            })
            .collect()
    }

    pub(crate) fn reasoning_resolution(
        &self,
        provider: ProviderId,
        model: Option<&str>,
        effort: Option<&str>,
    ) -> Result<
        prodex_provider_core::ProviderModelReasoningResolution,
        prodex_provider_core::ProviderModelReasoningError,
    > {
        provider_model_reasoning_resolution_with_catalog(provider, model, effort, &self.models)
    }

    pub(crate) fn is_degraded(&self) -> bool {
        self.status == DynamicCatalogStatus::Degraded
    }
}

#[derive(Clone, Debug)]
struct CatalogSource {
    path: PathBuf,
    required: bool,
}

pub(crate) fn canonical_sub_agent_providers() -> &'static [ProviderId] {
    PROVIDER_IMPLEMENTATION_ORDER
}

pub(crate) fn effective_provider_model_catalog(
    provider: ProviderId,
) -> EffectiveProviderModelCatalog {
    let Ok(paths) = AppPaths::discover() else {
        return degraded_catalog();
    };
    effective_provider_model_catalog_from_paths(&paths, provider)
}

pub(crate) fn effective_provider_model_catalog_from_paths(
    paths: &AppPaths,
    provider: ProviderId,
) -> EffectiveProviderModelCatalog {
    let (scope, api_key) = openai_catalog_auth_surface(paths, provider);
    // Codex's shared cache is a ChatGPT account catalog, not an API-key model
    // entitlement list. Never let it erase still-supported API-key choices.
    let sources = if api_key {
        Ok(Vec::new())
    } else {
        catalog_sources(paths, provider)
    };
    let Ok(sources) = sources else {
        return EffectiveProviderModelCatalog {
            scope,
            ..degraded_catalog()
        };
    };
    let mut models = Vec::new();
    let mut degraded = false;
    let mut usable_sources = 0;
    let model_limit = SUPER_CONFIGURED_MODEL_LIMIT
        .saturating_sub(prodex_provider_core::provider_model_catalog_json(provider).len());

    for source in &sources {
        if usable_sources >= SUPER_CONFIGURED_MODEL_PROFILE_LIMIT {
            degraded = true;
            break;
        }
        let entries = match load_catalog_source(source, provider) {
            CatalogSourceLoad::Missing => {
                degraded |= source.required;
                continue;
            }
            CatalogSourceLoad::Invalid => {
                degraded = true;
                continue;
            }
            CatalogSourceLoad::Entries(entries) => entries,
        };
        let usable =
            append_catalog_entries(provider, entries, model_limit, &mut models, &mut degraded);
        if !usable {
            degraded = true;
        } else if source.required {
            usable_sources += 1;
        }
        // An OpenAI cache belongs to one authenticated account. A usable active
        // profile snapshot must not be unioned with another account's shared cache.
        if models.len() >= model_limit || (provider == ProviderId::OpenAi && usable) {
            break;
        }
    }

    models.retain(|entry| {
        catalog_entry_model_id(entry)
            .is_some_and(|id| !provider_model_is_retired_in_scope(provider, id, scope))
    });
    let status = dynamic_catalog_status(&models, degraded);
    EffectiveProviderModelCatalog {
        models,
        status,
        scope,
    }
}

enum CatalogSourceLoad {
    Missing,
    Invalid,
    Entries(Vec<Value>),
}

fn load_catalog_source(source: &CatalogSource, provider: ProviderId) -> CatalogSourceLoad {
    let contents = match read_provider_model_catalog_text(&source.path) {
        Ok(Some(contents)) => contents,
        Ok(None) => return CatalogSourceLoad::Missing,
        Err(_) => return CatalogSourceLoad::Invalid,
    };
    match parse_catalog(provider, &contents) {
        Ok(entries) if entries.len() <= prodex_provider_core::PROVIDER_MODEL_CATALOG_HARD_LIMIT => {
            CatalogSourceLoad::Entries(entries)
        }
        Ok(_) | Err(_) => CatalogSourceLoad::Invalid,
    }
}

fn append_catalog_entries(
    provider: ProviderId,
    entries: Vec<Value>,
    model_limit: usize,
    models: &mut Vec<Value>,
    degraded: &mut bool,
) -> bool {
    let mut candidates = entries
        .into_iter()
        .filter_map(|entry| {
            if !catalog_entry_selectable(&entry) {
                return None;
            }
            let id = catalog_entry_model_id(&entry)?.to_string();
            let set_id = entry
                .get("id")
                .and_then(Value::as_str)
                .is_none_or(|id| id.trim().is_empty());
            Some(Some((entry, id, set_id)))
        })
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        return false;
    }

    let existing_ids = models
        .iter()
        .filter_map(catalog_entry_model_id)
        .collect::<Vec<_>>();
    let existing = existing_ids
        .iter()
        .map(|id| CatalogModel { id, aliases: &[] })
        .collect::<Vec<_>>();
    let candidate_ids = candidates
        .iter()
        .filter_map(|candidate| candidate.as_ref().map(|(_, id, _)| id.as_str()))
        .collect::<Vec<_>>();
    let accepted =
        merge_catalog_ids(&existing, &candidate_ids).expect("invalid sub-agent catalog identities");

    for index in accepted {
        let (entry, id, set_id) = candidates
            .get_mut(index)
            .and_then(Option::take)
            .expect("Mojo catalog merge returned a valid candidate index");
        models.push(catalog_entry_with_id(entry, provider, &id, set_id));
        if models.len() >= model_limit {
            *degraded = true;
            break;
        }
    }
    true
}

fn dynamic_catalog_status(models: &[Value], degraded: bool) -> DynamicCatalogStatus {
    if degraded {
        DynamicCatalogStatus::Degraded
    } else if models.is_empty() {
        DynamicCatalogStatus::NoDynamicCatalog
    } else {
        DynamicCatalogStatus::Available
    }
}

fn degraded_catalog() -> EffectiveProviderModelCatalog {
    EffectiveProviderModelCatalog {
        models: Vec::new(),
        status: DynamicCatalogStatus::Degraded,
        scope: ModelCatalogScope::Provider,
    }
}

fn openai_catalog_auth_surface(
    paths: &AppPaths,
    provider: ProviderId,
) -> (ModelCatalogScope, bool) {
    if provider != ProviderId::OpenAi {
        return (ModelCatalogScope::Provider, false);
    }
    let home = AppState::load(paths)
        .ok()
        .and_then(|state| {
            state
                .active_profile
                .as_ref()
                .and_then(|name| state.profiles.get(name))
                .filter(|profile| matches!(profile.provider, ProfileProvider::Openai))
                .map(|profile| profile.codex_home.clone())
        })
        .or_else(|| prodex_core::default_codex_home(paths).ok());
    let Some(home) = home else {
        return (ModelCatalogScope::Provider, false);
    };
    // Existing auth inspection owns secret parsing; only its non-secret summary
    // is used here. No quota call, token refresh or user-state mutation occurs.
    let auth = crate::read_auth_summary(&home);
    let scope = if auth.quota_compatible {
        ModelCatalogScope::Chatgpt
    } else {
        ModelCatalogScope::Provider
    };
    (scope, auth.label == "api-key")
}

fn catalog_sources(paths: &AppPaths, provider: ProviderId) -> anyhow::Result<Vec<CatalogSource>> {
    let mut sources = Vec::new();
    if provider == ProviderId::OpenAi
        && let Ok(state) = AppState::load(paths)
        && let Some(profile) = state
            .active_profile
            .as_ref()
            .and_then(|name| state.profiles.get(name))
        && matches!(profile.provider, ProfileProvider::Openai)
    {
        sources.push(CatalogSource {
            path: profile.codex_home.join(OPENAI_MODEL_CACHE_FILE),
            required: false,
        });
    }
    if let Some(file) = optional_catalog_file(provider) {
        sources.push(CatalogSource {
            path: prodex_core::default_codex_home(paths)?.join(file),
            required: false,
        });
    }
    let Some(profile_file) = profile_catalog_file(provider) else {
        return Ok(sources);
    };
    let state = AppState::load(paths)?;
    for profile in state.profiles.values() {
        if profile_provider_id(&profile.provider) != Some(provider) {
            continue;
        }
        sources.push(CatalogSource {
            path: profile.codex_home.join(profile_file),
            required: true,
        });
    }
    Ok(sources)
}

fn optional_catalog_file(provider: ProviderId) -> Option<&'static str> {
    match provider {
        ProviderId::OpenAi => Some(OPENAI_MODEL_CACHE_FILE),
        ProviderId::DeepSeek => Some("prodex-deepseek-model-catalog.json"),
        ProviderId::Gemini => Some("prodex-gemini-model-catalog.json"),
        ProviderId::Local => Some("prodex-local-model-catalog.json"),
        ProviderId::Anthropic | ProviderId::Copilot | ProviderId::Kiro | ProviderId::OpenCode => {
            None
        }
    }
}

fn profile_catalog_file(provider: ProviderId) -> Option<&'static str> {
    match provider {
        ProviderId::Copilot => Some(COPILOT_RUNTIME_MODEL_CATALOG_FILE),
        ProviderId::Gemini => Some("prodex-gemini-model-catalog.json"),
        ProviderId::Kiro => Some(KIRO_MODEL_CATALOG_FILE),
        ProviderId::OpenAi
        | ProviderId::Anthropic
        | ProviderId::DeepSeek
        | ProviderId::Local
        | ProviderId::OpenCode => None,
    }
}

fn profile_provider_id(provider: &ProfileProvider) -> Option<ProviderId> {
    match provider {
        ProfileProvider::Openai => Some(ProviderId::OpenAi),
        ProfileProvider::Gemini { .. } => Some(ProviderId::Gemini),
        ProfileProvider::Anthropic { .. } => Some(ProviderId::Anthropic),
        ProfileProvider::Copilot { .. } => Some(ProviderId::Copilot),
        ProfileProvider::Kiro { .. } => Some(ProviderId::Kiro),
        ProfileProvider::Agy { .. } => None,
    }
}

fn parse_catalog(provider: ProviderId, contents: &str) -> anyhow::Result<Vec<Value>> {
    if provider == ProviderId::Kiro {
        return parse_kiro_model_catalog_text(contents);
    }
    let value = serde_json::from_str::<Value>(contents)?;
    let models = value
        .get("models")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("provider model catalog is missing models array"))?;
    Ok(models)
}

fn catalog_entry_model_id(entry: &Value) -> Option<&str> {
    ["id", "model_id", "modelId", "slug", "model"]
        .into_iter()
        .find_map(|key| {
            entry
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
        })
}

fn catalog_entry_selectable(entry: &Value) -> bool {
    entry.get("supported_in_api").and_then(Value::as_bool) != Some(false)
        && entry.get("hidden").and_then(Value::as_bool) != Some(true)
        && entry
            .get("visibility")
            .and_then(Value::as_str)
            .is_none_or(|visibility| visibility.eq_ignore_ascii_case("list"))
}

fn catalog_entry_with_id(mut value: Value, provider: ProviderId, id: &str, set_id: bool) -> Value {
    if let Some(object) = value.as_object_mut() {
        if set_id {
            object.insert("id".to_string(), Value::String(id.to_string()));
        }
        object.insert(
            "provider".to_string(),
            Value::String(provider.label().to_string()),
        );
    }
    value
}

/// Imported account inventories restrict selection; Prodex-generated runtime
/// catalogs are derived metadata, not entitlement snapshots. They must not hide
/// newly bundled IDs after an upgrade. Both pickers share this source boundary.
pub(crate) fn provider_model_choices_from_discovery(
    provider: ProviderId,
    discovered: &[String],
    current_model: Option<&str>,
) -> Vec<ProviderModelChoice> {
    let account_inventory = match provider {
        ProviderId::OpenAi | ProviderId::Copilot | ProviderId::Kiro => true,
        ProviderId::Anthropic
        | ProviderId::DeepSeek
        | ProviderId::Gemini
        | ProviderId::Local
        | ProviderId::OpenCode => false,
    };
    if discovered.is_empty() {
        canonical_sub_agent_model_choices(provider, current_model)
    } else if account_inventory {
        resolve_provider_snapshot_model_choices(provider, discovered, current_model)
    } else {
        resolve_provider_model_choices(provider, discovered, current_model)
    }
}

pub(crate) fn canonical_sub_agent_model_choices(
    provider: ProviderId,
    current_model: Option<&str>,
) -> Vec<ProviderModelChoice> {
    resolve_provider_model_choices(provider, &[], current_model)
}

pub(crate) fn effective_provider_model_reasoning_resolution(
    provider: ProviderId,
    model: Option<&str>,
    effort: Option<&str>,
) -> Result<
    prodex_provider_core::ProviderModelReasoningResolution,
    prodex_provider_core::ProviderModelReasoningError,
> {
    effective_provider_model_catalog(provider).reasoning_resolution(provider, model, effort)
}

pub(crate) fn effective_sub_agent_efforts(
    provider: ProviderId,
    model: Option<&str>,
) -> Vec<SubAgentReasoningEffort> {
    sub_agent_efforts_from_resolution(
        effective_provider_model_reasoning_resolution(provider, model, None)
            .expect("effective provider reasoning catalog is invalid"),
    )
}

pub(crate) fn canonical_sub_agent_efforts(
    provider: ProviderId,
    model: Option<&str>,
) -> Vec<SubAgentReasoningEffort> {
    let resolution = provider_model_reasoning_resolution(provider, model, None)
        .expect("provider model reasoning resolution failed");
    sub_agent_efforts_from_resolution(resolution)
}

fn sub_agent_efforts_from_resolution(
    resolution: prodex_provider_core::ProviderModelReasoningResolution,
) -> Vec<SubAgentReasoningEffort> {
    if resolution.model_index.is_none() {
        return SubAgentReasoningEffort::ALL.to_vec();
    }

    resolution
        .supported_reasoning_efforts
        .iter()
        .filter_map(|effort| effort.label()?.parse::<SubAgentReasoningEffort>().ok())
        .collect()
}

pub(crate) fn provider_display_name(provider: ProviderId) -> &'static str {
    provider_implementation_registry()
        .get(provider)
        .map(|descriptor| descriptor.display_name())
        .unwrap_or(provider.label())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_merge_preserves_canonical_ids_and_fills_empty_ids() {
        let mut models = Vec::new();
        let mut degraded = false;
        assert!(append_catalog_entries(
            ProviderId::OpenAi,
            vec![
                serde_json::json!({"id": "\u{2003}", "model_id": "\u{2003} first \u{3000}", "slug": "ignored"}),
                serde_json::json!({"id": "FIRST", "hidden": false}),
                serde_json::json!({"id": " canonical ", "modelId": "ignored", "visibility": "LiSt"}),
                serde_json::json!({"model": "hidden", "visibility": " list"}),
            ],
            16,
            &mut models,
            &mut degraded,
        ));
        assert_eq!(
            models,
            [
                serde_json::json!({"id": "first", "model_id": "\u{2003} first \u{3000}", "slug": "ignored", "provider": "openai"}),
                serde_json::json!({"id": " canonical ", "modelId": "ignored", "visibility": "LiSt", "provider": "openai"}),
            ]
        );
        assert!(!degraded);
    }

    #[test]
    fn catalog_id_schema_and_visibility_rules() {
        let entry = serde_json::json!({
            "id": "  ",
            "model_id": " model-from-id ",
            "slug": "lower-priority"
        });
        assert_eq!(catalog_entry_model_id(&entry), Some("model-from-id"));
        assert_eq!(
            catalog_entry_model_id(&serde_json::json!({"modelId": " camel "})),
            Some("camel")
        );
        assert_eq!(
            catalog_entry_model_id(&serde_json::json!({"id": " \t"})),
            None
        );

        assert!(catalog_entry_selectable(
            &serde_json::json!({"visibility": "LIST"})
        ));
        assert!(!catalog_entry_selectable(&serde_json::json!({
            "visibility": "list "
        })));
        assert!(!catalog_entry_selectable(&serde_json::json!({
            "supported_in_api": false
        })));
        assert!(!catalog_entry_selectable(
            &serde_json::json!({"hidden": true})
        ));
        assert!(catalog_entry_selectable(
            &serde_json::json!({"visibility": 7})
        ));
        assert_eq!(
            dynamic_catalog_status(&[], false),
            DynamicCatalogStatus::NoDynamicCatalog
        );
        assert_eq!(
            dynamic_catalog_status(&[], true),
            DynamicCatalogStatus::Degraded
        );
        assert_eq!(
            dynamic_catalog_status(&[serde_json::json!({"id": "model"})], false),
            DynamicCatalogStatus::Available
        );
    }
}
