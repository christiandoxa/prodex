use super::{ProviderId, RuntimeDynamicCatalogModel, RuntimeModelCatalogError};
use crate::catalog::{
    PROVIDER_MODEL_CATALOG_HARD_LIMIT, provider_catalog_entries_for, provider_model_is_retired,
};
use prodex_kernel::{
    KernelError, provider_constraints::provider_copilot_prompt_token_limit,
    rich::merge_catalog_ids, super_provider_config::deepseek_catalog_static_models,
};
use serde::Deserialize;

const MAX_CATALOG_IDENTIFIER_BYTES: usize = 4_096;
const MAX_CATALOG_ALIASES: usize = 65_536;

/// Catalog metadata and token budgets for the runtime schema renderer.
#[derive(Debug, Deserialize)]
pub struct RuntimePlannedCatalogModel {
    pub slug: String,
    pub display_name: String,
    pub description: String,
    pub priority: usize,
    pub context_window: u64,
    pub auto_compact_token_limit: u64,
}

/// Host metadata for the launch, dynamic and bundled runtime models.
#[derive(Clone, Copy, Debug)]
pub struct RuntimeModelCatalogPlanInput<'a> {
    pub provider: ProviderId,
    pub launch_model: &'a str,
    pub context_window: u64,
    pub auto_compact_token_limit: u64,
    pub dynamic_models: &'a [RuntimeDynamicCatalogModel],
}

struct BundledRuntimeModel<'a> {
    slug: &'a str,
    display_name: &'a str,
    description: &'a str,
    context_window: Option<u64>,
    aliases: &'a [String],
}

#[derive(Clone, Copy)]
enum CatalogCandidate<'a> {
    Launch(&'a str),
    Dynamic(&'a RuntimeDynamicCatalogModel),
    Bundled(&'a BundledRuntimeModel<'a>),
}

impl<'a> CatalogCandidate<'a> {
    fn slug(self) -> &'a str {
        match self {
            Self::Launch(slug) => slug,
            Self::Dynamic(model) => &model.slug,
            Self::Bundled(model) => model.slug,
        }
    }
}

/// Plan Gemini, DeepSeek, Copilot, Kiro or Anthropic metadata, ordering and token budgets.
pub fn plan_runtime_model_catalog(
    input: RuntimeModelCatalogPlanInput<'_>,
) -> Result<Vec<RuntimePlannedCatalogModel>, RuntimeModelCatalogError> {
    let legacy_models;
    let bundled_models: Vec<_> = match input.provider {
        ProviderId::DeepSeek => {
            legacy_models =
                deepseek_catalog_static_models().map_err(RuntimeModelCatalogError::Kernel)?;
            legacy_models
                .iter()
                .map(|model| BundledRuntimeModel {
                    slug: &model.slug,
                    display_name: &model.display_name,
                    description: &model.description,
                    context_window: None,
                    aliases: &[],
                })
                .collect()
        }
        ProviderId::Gemini | ProviderId::Copilot | ProviderId::Kiro | ProviderId::Anthropic => {
            provider_catalog_entries_for(input.provider)
                .into_iter()
                .map(|model| BundledRuntimeModel {
                    slug: &model.id,
                    display_name: &model.display_name,
                    description: &model.description,
                    context_window: model.context_window_tokens,
                    aliases: &model.aliases,
                })
                .collect()
        }
        ProviderId::OpenAi | ProviderId::Local | ProviderId::OpenCode => {
            return Err(RuntimeModelCatalogError::Kernel(KernelError::InvalidInput));
        }
    };
    let uses_default_budgets = matches!(input.provider, ProviderId::DeepSeek | ProviderId::Gemini);
    if (uses_default_budgets && !input.dynamic_models.is_empty())
        || input.dynamic_models.len() > PROVIDER_MODEL_CATALOG_HARD_LIMIT
        || input
            .dynamic_models
            .iter()
            .any(|model| invalid_catalog_slug(&model.slug))
        || bundled_models.len() > PROVIDER_MODEL_CATALOG_HARD_LIMIT
        || bundled_models
            .iter()
            .map(|model| model.aliases.len())
            .sum::<usize>()
            > MAX_CATALOG_ALIASES
        || bundled_models.iter().any(|model| {
            invalid_catalog_slug(model.slug)
                || model
                    .aliases
                    .iter()
                    .any(|alias| alias.len() > MAX_CATALOG_IDENTIFIER_BYTES)
        })
    {
        return Err(RuntimeModelCatalogError::Kernel(KernelError::InvalidInput));
    }

    let candidates = std::iter::once(CatalogCandidate::Launch(input.launch_model))
        .chain(input.dynamic_models.iter().map(CatalogCandidate::Dynamic))
        .chain(bundled_models.iter().map(CatalogCandidate::Bundled))
        .collect::<Vec<_>>();
    let ids = candidates
        .iter()
        .map(|candidate| candidate.slug())
        .collect::<Vec<_>>();
    let accepted = merge_catalog_ids(&[], &ids).map_err(RuntimeModelCatalogError::Kernel)?;
    if accepted.len() > PROVIDER_MODEL_CATALOG_HARD_LIMIT {
        let label = if input.provider == ProviderId::Gemini {
            "Gemini"
        } else {
            "provider"
        };
        return Err(RuntimeModelCatalogError::Rejected(format!(
            "{label} model catalog exceeds the hard limit of {PROVIDER_MODEL_CATALOG_HARD_LIMIT} entries"
        )));
    }

    let fallback_description = match input.provider {
        ProviderId::DeepSeek => "DeepSeek model routed through the Prodex Responses adapter.",
        ProviderId::Gemini => "Gemini model routed through the Prodex Responses adapter.",
        _ => "External provider model routed through the Prodex Responses adapter.",
    };
    // Gemini's runtime metadata lookup matches catalog IDs without aliases.
    let use_catalog_aliases = input.provider != ProviderId::Gemini;
    let mut models = Vec::with_capacity(accepted.len());
    for (index, position) in accepted.into_iter().enumerate() {
        let candidate = candidates[position];
        let slug = candidate.slug().trim();
        let observed = find_runtime_dynamic_model(input.dynamic_models, slug);
        let bundled = bundled_models.iter().find(|model| {
            model.slug.eq_ignore_ascii_case(slug)
                || (use_catalog_aliases
                    && model
                        .aliases
                        .iter()
                        .any(|alias| alias.eq_ignore_ascii_case(slug)))
        });
        let (context_window, auto_compact_token_limit) = if uses_default_budgets {
            (input.context_window, input.auto_compact_token_limit)
        } else {
            let window = runtime_candidate_context(
                input,
                candidate,
                bundled.and_then(|model| model.context_window),
            )?;
            let context = window.unwrap_or(input.context_window);
            let compact = window
                .map(|tokens| tokens.saturating_mul(95) / 100)
                .unwrap_or(input.auto_compact_token_limit);
            (context, compact.min(context.saturating_sub(1)))
        };
        models.push(RuntimePlannedCatalogModel {
            slug: slug.to_owned(),
            display_name: observed
                .and_then(|model| model.display_name.as_deref())
                .or_else(|| bundled.map(|model| model.display_name))
                .unwrap_or(slug)
                .to_owned(),
            description: observed
                .and_then(|model| model.description.as_deref())
                .or_else(|| bundled.map(|model| model.description))
                .unwrap_or(fallback_description)
                .to_owned(),
            priority: index + 1,
            context_window,
            auto_compact_token_limit,
        });
    }
    models.retain(|model| !provider_model_is_retired(input.provider, &model.slug));
    Ok(models)
}

fn invalid_catalog_slug(slug: &str) -> bool {
    slug.is_empty() || slug.len() > MAX_CATALOG_IDENTIFIER_BYTES
}

fn find_runtime_dynamic_model<'a>(
    models: &'a [RuntimeDynamicCatalogModel],
    slug: &str,
) -> Option<&'a RuntimeDynamicCatalogModel> {
    models
        .iter()
        .find(|model| model.slug.eq_ignore_ascii_case(slug))
}

fn runtime_candidate_context(
    input: RuntimeModelCatalogPlanInput<'_>,
    candidate: CatalogCandidate<'_>,
    matched_bundled_context: Option<u64>,
) -> Result<Option<u64>, RuntimeModelCatalogError> {
    // The launch budget matches the original slug. Display metadata uses the trimmed slug.
    let (observed, fallback) = match candidate {
        CatalogCandidate::Launch(slug) => (
            find_runtime_dynamic_model(input.dynamic_models, slug)
                .and_then(|model| model.context_window),
            matched_bundled_context,
        ),
        CatalogCandidate::Dynamic(model) => (model.context_window, None),
        CatalogCandidate::Bundled(model) => (None, model.context_window),
    };
    if observed.is_some() || input.provider != ProviderId::Copilot {
        return Ok(observed.or(fallback));
    }
    let prompt_window = provider_copilot_prompt_token_limit(candidate.slug())
        .map_err(RuntimeModelCatalogError::Kernel)?
        .map(|tokens| tokens as u64);
    Ok(prompt_window.or(matched_bundled_context).or(fallback))
}
