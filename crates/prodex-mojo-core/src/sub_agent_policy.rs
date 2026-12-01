mod config_validation;
pub use config_validation::{
    ConfigReasoningState, ConfigUrlState, ConfigValidationAction, config_validation_plan,
    provider_url_violation,
};
mod rendering;
pub use rendering::{
    SubAgentDryRunRender, SubAgentOverlayRender, redact_session_argument,
    render_disabled_dry_run_report, render_enabled_dry_run_report, render_overlay,
    render_slot_lock_name,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderUrlViolation {
    LocalRequiresUrl,
    NonLocalRejectsUrl,
}

#[cfg(test)]
#[path = "sub_agent_policy/tests.rs"]
mod tests;
