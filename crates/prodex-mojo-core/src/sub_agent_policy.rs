use crate::MojoError;

mod config_validation;
pub use config_validation::{
    ConfigReasoningState, ConfigUrlState, ConfigValidationAction, config_validation_plan,
    provider_url_violation,
};
mod catalog_planning;
pub use catalog_planning::catalog_entry_plan;
mod rendering;
pub use rendering::{
    SubAgentDryRunRender, SubAgentOverlayRender, redact_session_argument,
    render_disabled_dry_run_report, render_enabled_dry_run_report, render_overlay,
    render_slot_lock_name,
};

const ABI_VERSION: i64 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderUrlViolation {
    LocalRequiresUrl,
    NonLocalRejectsUrl,
}

/// The normalized model id and visibility decision for one dynamic catalog entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogEntryPlan {
    /// Selected id field and its trimmed UTF-8 byte range in that field.
    pub model_id: Option<(usize, usize, usize)>,
    /// Whether the Rust JSON adapter should populate its canonical `id` field.
    pub set_id: bool,
    /// Whether the model should be offered to the caller.
    pub selectable: bool,
}

unsafe extern "C" {
    fn prodex_sub_agent_catalog_entry_v1(
        abi_version: i64,
        fields_address: u64,
        field_count: i64,
        flags: i64,
        result_address: u64,
    ) -> i64;
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CatalogStringView {
    ptr: u64,
    len: u64,
}

#[cfg(test)]
#[path = "sub_agent_policy/tests.rs"]
mod tests;
