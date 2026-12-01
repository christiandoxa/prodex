mod casefold;
pub use casefold::{
    ascii_casefold_contains, ascii_casefold_ends_with, ascii_casefold_equal_exact,
    ascii_casefold_find, ascii_casefold_starts_with,
};

use super::{MojoError, RICH_STATUS_UTF8, issue, status_error};
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

#[path = "catalog_planner.rs"]
mod catalog_planner;
pub use catalog_planner::{
    CatalogChoicesPlan, CatalogConfigurationInput, CatalogConfigurationPlan, CatalogPlanModel,
    CatalogPlanRole, CatalogPlannedModel, plan_catalog_configuration, plan_dynamic_catalog,
};

const CATALOG_MAX_MODELS: usize = 1_024;
const CATALOG_MAX_INPUT_MODELS: usize = 65_536;
const CATALOG_MAX_IDENTIFIER_BYTES: usize = 4_096;
const CATALOG_MAX_QUERY_BYTES: usize = 65_536;
const CATALOG_DEFAULT_REASONING_EFFORTS: &[&str] = &[
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];

#[derive(Debug, Clone, Copy)]
pub struct CatalogModel<'a> {
    pub id: &'a str,
    pub aliases: &'a [&'a str],
}

#[derive(Debug, Clone, Copy)]
pub struct CatalogReasoningModel<'a> {
    pub id: &'a str,
    pub aliases: &'a [&'a str],
    /// Omitted metadata uses the provider-wide effort set. An explicitly
    /// empty slice offers no reasoning efforts.
    pub efforts: Option<&'a [&'a str]>,
    pub default_effort: Option<&'a str>,
}

impl<'a> CatalogReasoningModel<'a> {
    fn identity(&self) -> CatalogModel<'a> {
        CatalogModel {
            id: self.id,
            aliases: self.aliases,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogReasoningPlan {
    pub model_index: Option<usize>,
    pub supported_efforts: Vec<String>,
    pub selected_effort: Option<String>,
    pub default_effort: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogChoice {
    ProviderDefault,
    Catalog(usize),
    Configured(usize),
    Current,
    Custom,
}

fn validate_catalog_models<'a>(
    models: impl ExactSizeIterator<Item = CatalogModel<'a>>,
) -> Result<(), MojoError> {
    if models.len() > CATALOG_MAX_MODELS {
        return Err(MojoError::InvalidInput);
    }
    let mut alias_count = 0_usize;
    for model in models {
        alias_count = alias_count.saturating_add(model.aliases.len());
        if alias_count > CATALOG_MAX_INPUT_MODELS
            || model.id.len() > CATALOG_MAX_IDENTIFIER_BYTES
            || model
                .aliases
                .iter()
                .any(|alias| alias.len() > CATALOG_MAX_IDENTIFIER_BYTES)
        {
            return Err(MojoError::InvalidInput);
        }
    }
    Ok(())
}

pub fn resolve_catalog_model(
    models: &[CatalogModel<'_>],
    model: &str,
) -> Result<Option<usize>, MojoError> {
    if model.len() > CATALOG_MAX_IDENTIFIER_BYTES {
        return Ok(None);
    }
    resolve_catalog_model_exact(models, model.trim())
}

pub fn resolve_catalog_model_exact(
    models: &[CatalogModel<'_>],
    model: &str,
) -> Result<Option<usize>, MojoError> {
    if model.len() > CATALOG_MAX_IDENTIFIER_BYTES {
        return Ok(None);
    }
    validate_catalog_identities(models)?;
    Ok(find_catalog_model(models.iter().copied(), model))
}

fn find_catalog_model<'a>(
    mut models: impl Iterator<Item = CatalogModel<'a>>,
    model: &str,
) -> Option<usize> {
    if model.is_empty() {
        return None;
    }
    models.position(|entry| {
        entry.id.eq_ignore_ascii_case(model)
            || entry
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(model))
    })
}

fn catalog_choice<'a>(
    models: &[CatalogModel<'a>],
    query: &'a str,
    otherwise: CatalogChoice,
) -> (CatalogChoice, &'a str) {
    match find_catalog_model(models.iter().copied(), query.trim()) {
        Some(index) => (CatalogChoice::Catalog(index), models[index].id),
        None => (otherwise, query),
    }
}

pub fn plan_catalog_choices(
    models: &[CatalogModel<'_>],
    configured_models: &[&str],
    current_model: Option<&str>,
) -> Result<Vec<CatalogChoice>, MojoError> {
    if configured_models.len() > CATALOG_MAX_INPUT_MODELS {
        return Err(MojoError::InvalidInput);
    }
    validate_catalog_identities(models)?;
    let current_model = current_model.filter(|model| !model.trim().is_empty());
    if current_model
        .into_iter()
        .chain(configured_models.iter().copied())
        .any(|model| model.len() > CATALOG_MAX_QUERY_BYTES)
    {
        return Err(status_error(RICH_STATUS_UTF8, 6, 0, 0, 0));
    }

    let mut choices = vec![CatalogChoice::ProviderDefault];
    let mut seen = HashSet::new();
    for (index, model) in models.iter().enumerate() {
        if seen.insert(AsciiModelId(model.id)) {
            choices.push(CatalogChoice::Catalog(index));
        }
    }
    let current = current_model
        .map(|model| catalog_choice(models, model, CatalogChoice::Current))
        .filter(|(_, id)| !seen.contains(&AsciiModelId(id)));
    let configured_limit = CATALOG_MAX_MODELS + 1 - usize::from(current.is_some());
    for (index, model) in configured_models.iter().enumerate() {
        if choices.len() >= configured_limit {
            break;
        }
        if model.trim().is_empty() {
            continue;
        }
        let (choice, id) = catalog_choice(models, model, CatalogChoice::Configured(index));
        if current.is_some_and(|(_, current_id)| current_id.eq_ignore_ascii_case(id)) {
            continue;
        }
        if seen.insert(AsciiModelId(id)) {
            choices.push(choice);
        }
    }
    if choices.len() <= CATALOG_MAX_MODELS {
        choices.extend(current.map(|(choice, _)| choice));
    }
    choices.push(CatalogChoice::Custom);
    Ok(choices)
}

fn validate_catalog_identities(models: &[CatalogModel<'_>]) -> Result<(), MojoError> {
    validate_catalog_models(models.iter().copied())?;
    if models.iter().any(|entry| entry.id.is_empty()) {
        return Err(status_error(RICH_STATUS_UTF8, 6, 0, 0, 0));
    }
    Ok(())
}

#[derive(Eq)]
pub(super) struct AsciiModelId<'a>(pub(super) &'a str);

impl PartialEq for AsciiModelId<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(other.0)
    }
}

impl Hash for AsciiModelId<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.len().hash(state);
        for byte in self.0.bytes() {
            state.write_u8(byte.to_ascii_lowercase());
        }
    }
}

pub fn merge_catalog_ids(
    models: &[CatalogModel<'_>],
    additional_ids: &[&str],
) -> Result<Vec<usize>, MojoError> {
    if additional_ids.len() > CATALOG_MAX_INPUT_MODELS {
        return Err(MojoError::InvalidInput);
    }
    validate_catalog_identities(models)?;
    let mut seen = models
        .iter()
        .flat_map(|model| std::iter::once(model.id).chain(model.aliases.iter().copied()))
        .map(AsciiModelId)
        .collect::<HashSet<_>>();
    Ok(additional_ids
        .iter()
        .enumerate()
        .filter_map(|(index, id)| {
            let id = id.trim();
            (!id.is_empty() && seen.insert(AsciiModelId(id))).then_some(index)
        })
        .collect())
}

pub fn resolve_catalog_reasoning(
    models: &[CatalogReasoningModel<'_>],
    requested_model: Option<&str>,
    fallback_model: Option<&str>,
    requested_effort: Option<&str>,
) -> Result<CatalogReasoningPlan, MojoError> {
    validate_catalog_models(models.iter().map(CatalogReasoningModel::identity))?;
    let mut effort_count = 0_usize;
    for model in models {
        let efforts = model.efforts.unwrap_or_default();
        effort_count = effort_count.saturating_add(efforts.len());
        if effort_count > CATALOG_MAX_INPUT_MODELS
            || efforts
                .iter()
                .any(|effort| effort.len() > CATALOG_MAX_IDENTIFIER_BYTES)
        {
            return Err(MojoError::InvalidInput);
        }
    }
    if models.iter().any(|model| {
        model.id.is_empty()
            || model
                .default_effort
                .is_some_and(|effort| effort.len() > CATALOG_MAX_QUERY_BYTES)
    }) || [requested_model, fallback_model, requested_effort]
        .into_iter()
        .flatten()
        .any(|value| value.len() > CATALOG_MAX_QUERY_BYTES)
    {
        return Err(status_error(RICH_STATUS_UTF8, 6, 0, 0, 0));
    }

    let model_index = [requested_model, fallback_model]
        .into_iter()
        .flatten()
        .find_map(|query| {
            find_catalog_model(
                models.iter().map(CatalogReasoningModel::identity),
                query.trim(),
            )
        });
    let Some(index) = model_index else {
        return Ok(CatalogReasoningPlan {
            model_index: None,
            supported_efforts: Vec::new(),
            selected_effort: None,
            default_effort: None,
        });
    };
    let model = models[index];
    let mut seen = HashSet::new();
    let supported_efforts: Vec<String> = model
        .efforts
        .unwrap_or(CATALOG_DEFAULT_REASONING_EFFORTS)
        .iter()
        .map(|effort| effort.trim())
        .filter(|effort| !effort.is_empty() && seen.insert(AsciiModelId(effort)))
        .map(str::to_owned)
        .collect();
    let default_effort = model
        .default_effort
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            model
                .efforts
                .is_none()
                .then_some(CATALOG_DEFAULT_REASONING_EFFORTS[0])
        });
    let selected_effort = match requested_effort {
        Some(requested) => {
            let query = requested.trim();
            Some(
                supported_efforts
                    .iter()
                    .find(|effort| effort.eq_ignore_ascii_case(query))
                    .cloned()
                    .ok_or_else(|| unsupported_reasoning_effort(requested, None))?,
            )
        }
        None => default_effort.map(str::to_owned),
    };
    Ok(CatalogReasoningPlan {
        model_index,
        supported_efforts,
        selected_effort,
        default_effort: default_effort.map(str::to_owned),
    })
}

fn unsupported_reasoning_effort(effort: &str, model_index: Option<usize>) -> MojoError {
    let after_leading_space = effort.trim_start();
    issue(
        6,
        5,
        0,
        model_index.map_or(-1, |index| index as i64),
        (effort.len() - after_leading_space.len()) as i64,
        after_leading_space.trim_end().len() as i64,
    )
}
