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
    fn prodex_sub_agent_child_argv_plan_v1(
        abi_version: i64,
        provider_class: i64,
        presidio_enabled: i64,
        tool_count: i64,
        model_present: i64,
        effort_present: i64,
        actions_address: u64,
        action_capacity: i64,
        written_address: u64,
    ) -> i64;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildArgvAction {
    Super,
    NoSubAgent,
    Presidio,
    NoPresidio,
    RequireTool,
    OpenAiProvider,
    LocalProvider,
    NamedProvider,
    Model,
    Effort,
    Exec,
    Task,
}

pub fn child_argv_plan(
    provider_is_openai: bool,
    provider_is_local: bool,
    presidio_enabled: bool,
    tool_count: usize,
    model_present: bool,
    effort_present: bool,
) -> Result<Vec<ChildArgvAction>, MojoError> {
    if provider_is_openai && provider_is_local {
        return Err(MojoError::InvalidInput);
    }
    let provider_class = if provider_is_openai {
        0
    } else if provider_is_local {
        1
    } else {
        2
    };
    let capacity = tool_count.checked_add(8).ok_or(MojoError::InvalidInput)?;
    let mut actions = vec![-1_i64; capacity];
    let mut written = -1_i64;
    let status = unsafe {
        prodex_sub_agent_child_argv_plan_v1(
            ABI_VERSION,
            provider_class,
            i64::from(presidio_enabled),
            i64::try_from(tool_count).map_err(|_| MojoError::InvalidInput)?,
            i64::from(model_present),
            i64::from(effort_present),
            actions.as_mut_ptr() as usize as u64,
            i64::try_from(actions.len()).map_err(|_| MojoError::InvalidInput)?,
            (&mut written as *mut i64) as usize as u64,
        )
    };
    match status {
        0 => {}
        1 => return Err(MojoError::InvalidInput),
        2 => return Err(MojoError::Capacity),
        4 => return Err(MojoError::AbiMismatch),
        _ => return Err(MojoError::InvalidOutput),
    }
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > actions.len() {
        return Err(MojoError::InvalidOutput);
    }
    actions.truncate(written);
    actions
        .into_iter()
        .map(|action| {
            Ok(match action {
                0 => ChildArgvAction::Super,
                1 => ChildArgvAction::NoSubAgent,
                2 => ChildArgvAction::Presidio,
                3 => ChildArgvAction::NoPresidio,
                4 => ChildArgvAction::RequireTool,
                5 => ChildArgvAction::OpenAiProvider,
                6 => ChildArgvAction::LocalProvider,
                7 => ChildArgvAction::NamedProvider,
                8 => ChildArgvAction::Model,
                9 => ChildArgvAction::Effort,
                10 => ChildArgvAction::Exec,
                11 => ChildArgvAction::Task,
                _ => return Err(MojoError::InvalidOutput),
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "sub_agent_policy/tests.rs"]
mod tests;
