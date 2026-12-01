use super::ProviderUrlViolation;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigReasoningState {
    Absent,
    Valid,
    InvalidCatalog,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigUrlState {
    Absent,
    Invalid,
    Valid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigValidationAction {
    Valid,
    ModelNonempty,
    InvalidReasoningCatalog,
    UnsupportedReasoning,
    InvalidUrl,
    LocalRequiresUrl,
    NonLocalRejectsUrl,
}

pub const fn provider_url_violation(
    provider_is_local: bool,
    url_present: bool,
) -> Option<ProviderUrlViolation> {
    match (provider_is_local, url_present) {
        (true, false) => Some(ProviderUrlViolation::LocalRequiresUrl),
        (false, true) => Some(ProviderUrlViolation::NonLocalRejectsUrl),
        (true, true) | (false, false) => None,
    }
}

/// Chooses the first sub-agent configuration error after Rust has acquired and
/// validated provider-catalog and URL facts.
pub fn config_validation_plan(
    model: Option<&str>,
    reasoning: ConfigReasoningState,
    url: ConfigUrlState,
    provider_is_local: bool,
) -> ConfigValidationAction {
    use ConfigValidationAction as Action;
    if model.is_some_and(|model| model.trim().is_empty()) {
        return Action::ModelNonempty;
    }
    match reasoning {
        ConfigReasoningState::InvalidCatalog => return Action::InvalidReasoningCatalog,
        ConfigReasoningState::Unsupported => return Action::UnsupportedReasoning,
        ConfigReasoningState::Absent | ConfigReasoningState::Valid => {}
    }
    if url == ConfigUrlState::Invalid {
        return Action::InvalidUrl;
    }
    match provider_url_violation(provider_is_local, url == ConfigUrlState::Valid) {
        Some(ProviderUrlViolation::LocalRequiresUrl) => Action::LocalRequiresUrl,
        Some(ProviderUrlViolation::NonLocalRejectsUrl) => Action::NonLocalRejectsUrl,
        None => Action::Valid,
    }
}
