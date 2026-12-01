use super::catalog::{
    AsciiModelId, CATALOG_MAX_IDENTIFIER_BYTES, CATALOG_MAX_INPUT_MODELS, CATALOG_MAX_MODELS,
    CATALOG_MAX_QUERY_BYTES,
};
use super::{MojoError, issue};
use std::collections::HashSet;

fn validate_plan_models(models: &[CatalogPlanModel<'_>]) -> Result<(), MojoError> {
    if models.len() > CATALOG_MAX_MODELS {
        return Err(MojoError::InvalidInput);
    }
    let (effort_count, alias_count) = models
        .iter()
        .try_fold((0_usize, 0_usize), |(effort_count, alias_count), model| {
            effort_count
                .checked_add(model.efforts.len())
                .and_then(|effort_count| {
                    alias_count
                        .checked_add(model.aliases.len())
                        .map(|alias_count| (effort_count, alias_count))
                })
        })
        .ok_or(MojoError::InvalidInput)?;
    if effort_count > CATALOG_MAX_INPUT_MODELS || alias_count > CATALOG_MAX_INPUT_MODELS {
        return Err(MojoError::InvalidInput);
    }
    for model in models {
        if model.priority > i64::MAX as u64
            || model.id.len() > CATALOG_MAX_IDENTIFIER_BYTES
            || model.label.len() > CATALOG_MAX_QUERY_BYTES
            || model
                .default_effort
                .is_some_and(|effort| effort.len() > CATALOG_MAX_QUERY_BYTES)
            || model
                .efforts
                .iter()
                .any(|effort| effort.len() > CATALOG_MAX_QUERY_BYTES)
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

/// Filters, orders, deduplicates, and returns a dynamic production catalog.
pub fn plan_dynamic_catalog(
    models: &[CatalogPlanModel<'_>],
) -> Result<CatalogChoicesPlan, MojoError> {
    validate_plan_models(models)?;
    let mut candidates = models
        .iter()
        .enumerate()
        .filter_map(|(source_index, model)| {
            model.selectable_id().map(|id| (source_index, model, id))
        })
        .collect::<Vec<_>>();
    candidates.sort_by_key(|(_, model, id)| (model.priority, *id));
    let mut ids = HashSet::new();
    let mut planned = Vec::with_capacity(candidates.len());
    for (source_index, model, id) in candidates {
        if !ids.insert(AsciiModelId(id)) {
            continue;
        }
        let label = model.label.trim();
        if label.is_empty() {
            return Err(MojoError::InvalidOutput);
        }
        let mut seen_efforts = HashSet::new();
        let efforts = model
            .efforts
            .iter()
            .map(|effort| effort.trim())
            .filter(|effort| !effort.is_empty() && seen_efforts.insert(AsciiModelId(effort)))
            .map(str::to_owned)
            .collect();
        let default_effort = model
            .default_effort
            .map(str::trim)
            .filter(|value| {
                !value.is_empty()
                    && model
                        .efforts
                        .iter()
                        .any(|effort| effort.trim().eq_ignore_ascii_case(value))
            })
            .map(str::to_owned);
        planned.push(CatalogPlannedModel {
            source_index,
            id: id.to_owned(),
            label: label.to_owned(),
            efforts,
            default_effort,
        });
    }
    Ok(CatalogChoicesPlan { models: planned })
}

/// Resolves model/effort precedence for main or sub-agent launches.
pub fn plan_catalog_configuration(
    input: CatalogConfigurationInput<'_>,
) -> Result<CatalogConfigurationPlan, MojoError> {
    if input.fallback_efforts.len() > CATALOG_MAX_INPUT_MODELS
        || input
            .fallback_efforts
            .iter()
            .copied()
            .chain(
                [
                    input.current,
                    input.provider_default,
                    input.catalog_default,
                    input.explicit_model,
                    input.remembered_model,
                    input.explicit_effort,
                    input.remembered_effort,
                ]
                .into_iter()
                .flatten(),
            )
            .any(|value| value.len() > CATALOG_MAX_QUERY_BYTES)
    {
        return Err(MojoError::InvalidInput);
    }
    validate_plan_models(input.models)?;

    let find_model = |query: &str| {
        let query = query.trim();
        if query.is_empty() {
            return None;
        }
        input.models.iter().position(|model| {
            model.selectable_id().is_some_and(|id| {
                id.eq_ignore_ascii_case(query)
                    || model
                        .aliases
                        .iter()
                        .any(|alias| alias.eq_ignore_ascii_case(query))
            })
        })
    };
    let mut selected_model = input.explicit_model;
    let mut effort_model_index = selected_model.and_then(find_model);
    match input.role {
        CatalogPlanRole::Main if selected_model.is_none() => {
            let remembered = [input.remembered_model, input.current]
                .into_iter()
                .flatten()
                .find_map(|model| find_model(model).map(|index| (model, index)));
            if let Some((model, index)) = remembered {
                selected_model = Some(model);
                effort_model_index = Some(index);
            } else {
                selected_model = input.catalog_default.or(input.provider_default);
                effort_model_index = selected_model.and_then(find_model);
            }
        }
        CatalogPlanRole::SubAgent => {
            if let Some(index) = effort_model_index {
                selected_model = Some(input.models[index].id);
            } else {
                effort_model_index = input.provider_default.and_then(find_model);
            }
        }
        CatalogPlanRole::Main => {}
    }

    let effort_model = effort_model_index.map(|index| input.models[index]);
    let effort_options = effort_model.map_or(input.fallback_efforts, |model| model.efforts);
    let available_efforts = || {
        effort_options
            .iter()
            .map(|effort| effort.trim())
            .filter(|effort| !effort.is_empty())
    };
    let default_effort = effort_model
        .and_then(|model| model.default_effort)
        .map(str::trim)
        .filter(|effort| !effort.is_empty())
        .or_else(|| available_efforts().next());
    let matching_effort = |query: &str| {
        let query = query.trim();
        available_efforts().find(|effort| effort.eq_ignore_ascii_case(query))
    };
    let selected_effort = if let Some(explicit) = input.explicit_effort {
        let selected = matching_effort(explicit).ok_or_else(|| {
            let after_leading_space = explicit.trim_start();
            issue(
                6,
                5,
                0,
                effort_model_index.map_or(-1, |index| index as i64),
                (explicit.len() - after_leading_space.len()) as i64,
                after_leading_space.trim_end().len() as i64,
            )
        })?;
        Some(selected)
    } else if input.role == CatalogPlanRole::Main
        && selected_model
            .zip(input.remembered_model)
            .is_some_and(|(selected, remembered)| {
                selected.trim().eq_ignore_ascii_case(remembered.trim())
            })
    {
        input
            .remembered_effort
            .and_then(matching_effort)
            .or(default_effort)
    } else {
        default_effort
    };
    Ok(CatalogConfigurationPlan {
        selected_model: selected_model.map(str::to_owned),
        selected_effort: selected_effort.map(str::to_owned),
        default_effort: default_effort.map(str::to_owned),
    })
}

/// Selects which launch configuration semantics the planner applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogPlanRole {
    Main,
    SubAgent,
}

/// Borrowed catalog metadata passed to one coarse Mojo planning call.
#[derive(Debug, Clone, Copy)]
pub struct CatalogPlanModel<'a> {
    pub id: &'a str,
    pub aliases: &'a [&'a str],
    pub label: &'a str,
    pub priority: u64,
    pub supported: bool,
    pub hidden: bool,
    pub listed: bool,
    pub efforts: &'a [&'a str],
    pub default_effort: Option<&'a str>,
}

impl CatalogPlanModel<'_> {
    fn selectable_id(&self) -> Option<&str> {
        let id = self.id.trim();
        (self.supported && !self.hidden && self.listed && !id.is_empty()).then_some(id)
    }
}

/// Ordered, filtered catalog model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogPlannedModel {
    pub source_index: usize,
    pub id: String,
    pub label: String,
    pub efforts: Vec<String>,
    pub default_effort: Option<String>,
}

/// Validated dynamic catalog choice plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogChoicesPlan {
    pub models: Vec<CatalogPlannedModel>,
}

/// Inputs for remembered/default model and effort resolution.
#[derive(Debug, Clone, Copy)]
pub struct CatalogConfigurationInput<'a> {
    pub role: CatalogPlanRole,
    pub models: &'a [CatalogPlanModel<'a>],
    pub current: Option<&'a str>,
    pub provider_default: Option<&'a str>,
    pub catalog_default: Option<&'a str>,
    pub explicit_model: Option<&'a str>,
    pub remembered_model: Option<&'a str>,
    pub explicit_effort: Option<&'a str>,
    pub remembered_effort: Option<&'a str>,
    pub fallback_efforts: &'a [&'a str],
}

/// Resolved model and reasoning-effort values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogConfigurationPlan {
    pub selected_model: Option<String>,
    pub selected_effort: Option<String>,
    pub default_effort: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_catalog_accepts_models_without_efforts() {
        let plan = plan_dynamic_catalog(&[CatalogPlanModel {
            id: "model",
            aliases: &[],
            label: "Model",
            priority: 0,
            supported: true,
            hidden: false,
            listed: true,
            efforts: &[],
            default_effort: None,
        }])
        .unwrap();

        assert_eq!(
            plan.models,
            [CatalogPlannedModel {
                source_index: 0,
                id: "model".to_string(),
                label: "Model".to_string(),
                efforts: Vec::new(),
                default_effort: None,
            }]
        );
    }

    #[test]
    fn configuration_matches_trimmed_catalog_ids() {
        let input = CatalogConfigurationInput {
            role: CatalogPlanRole::Main,
            models: &[CatalogPlanModel {
                id: " model ",
                aliases: &[],
                label: "Model",
                priority: 0,
                supported: true,
                hidden: false,
                listed: true,
                efforts: &["medium"],
                default_effort: None,
            }],
            current: None,
            provider_default: Some("model"),
            catalog_default: None,
            explicit_model: None,
            remembered_model: None,
            explicit_effort: None,
            remembered_effort: None,
            fallback_efforts: &[],
        };
        let plan = plan_catalog_configuration(input).unwrap();

        assert_eq!(plan.selected_model.as_deref(), Some("model"));
        assert_eq!(plan.selected_effort.as_deref(), Some("medium"));
        assert_eq!(
            plan_catalog_configuration(CatalogConfigurationInput {
                explicit_effort: Some("\u{3000}unknown  "),
                ..input
            }),
            Err(issue(6, 5, 0, 0, 3, 7))
        );
    }
}
