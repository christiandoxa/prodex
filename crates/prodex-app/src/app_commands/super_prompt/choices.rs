use super::prompt_choice;
use crate::provider_display_name;
use anyhow::Result;

pub(in crate::app_commands) fn prompt_super_choice(
    title: &str,
    choices: &[String],
    selected: usize,
    escape_selects_last: bool,
) -> Result<usize> {
    prompt_choice(
        "Prodex Super",
        "Super sub-agent prompt TUI",
        title,
        choices,
        selected,
        escape_selects_last,
    )
}

pub(in crate::app_commands) fn super_prompt_provider_choice_label(
    provider: prodex_provider_core::ProviderId,
    session_affinity: bool,
) -> String {
    let name = provider_display_name(provider);
    if session_affinity {
        format!("{name} (session affinity)")
    } else {
        name.to_owned()
    }
}

pub(in crate::app_commands) fn super_prompt_provider_choice_index(
    providers: &[prodex_provider_core::ProviderId],
    current: Option<prodex_provider_core::ProviderId>,
) -> usize {
    current
        .and_then(|provider| providers.iter().position(|value| *value == provider))
        .unwrap_or(0)
}

pub(in crate::app_commands) fn super_prompt_model_choice_label(
    choice: &prodex_provider_core::ProviderModelChoice,
    label: &str,
) -> String {
    match choice {
        prodex_provider_core::ProviderModelChoice::ProviderDefault => "provider default".into(),
        prodex_provider_core::ProviderModelChoice::Model(_) => label.to_owned(),
        prodex_provider_core::ProviderModelChoice::Custom => "custom model...".into(),
    }
}

pub(in crate::app_commands) fn super_prompt_model_choice_id_label(
    choice: &prodex_provider_core::ProviderModelChoice,
) -> String {
    let label = match choice {
        prodex_provider_core::ProviderModelChoice::Model(model) => model.as_str(),
        prodex_provider_core::ProviderModelChoice::ProviderDefault
        | prodex_provider_core::ProviderModelChoice::Custom => "",
    };
    super_prompt_model_choice_label(choice, label)
}

pub(in crate::app_commands) fn super_prompt_model_choice_index(
    choices: &[prodex_provider_core::ProviderModelChoice],
    current_model: Option<&str>,
) -> usize {
    current_model.and_then(|current| choices.iter().position(|choice| {
        matches!(choice, prodex_provider_core::ProviderModelChoice::Model(model) if model.eq_ignore_ascii_case(current))
    })).unwrap_or(0)
}

pub(in crate::app_commands) fn super_prompt_effort_label(effort: Option<&str>) -> String {
    effort.unwrap_or("provider default").to_owned()
}

pub(in crate::app_commands) fn super_prompt_effort_choice_index(
    efforts: &[Option<&str>],
    current: Option<&str>,
    case_insensitive: bool,
) -> usize {
    current
        .and_then(|current| {
            efforts.iter().position(|effort| {
                effort.is_some_and(|effort| {
                    if case_insensitive {
                        effort.eq_ignore_ascii_case(current)
                    } else {
                        effort == current
                    }
                })
            })
        })
        .unwrap_or(0)
}
