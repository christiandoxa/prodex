mod config_validation;
pub use config_validation::{
    ConfigReasoningState, ConfigUrlState, ConfigValidationAction, config_validation_plan,
    provider_url_violation,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderUrlViolation {
    LocalRequiresUrl,
    NonLocalRejectsUrl,
}

#[cfg(test)]
#[path = "sub_agent_policy/tests.rs"]
mod tests;
