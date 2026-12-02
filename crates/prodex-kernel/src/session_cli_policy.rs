//! Typed session resume and prompt-write decisions.

use crate::KernelError;

#[path = "session_cli_policy/output.rs"]
mod output;
pub use output::{
    SessionPromptWriteOutputEventAction, SessionPromptWriteOutputEventInput, output_event_plan,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionResumeRepairAction {
    InspectUnrepairable,
    Continue,
    Reject,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionPromptWriteQueueAction {
    QueueFailed,
    NotAddressable,
    Ambiguous,
    PendingObserved,
    AwaitRollout,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionPromptWriteQueuePlan {
    pub retry: bool,
    pub action: SessionPromptWriteQueueAction,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionPromptWriteProcessRole {
    PlainProdex = 0,
    CodexWriter = 1,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionPromptWriteResolutionPlan {
    pub stale: bool,
    pub no_session: bool,
    pub retry: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionPromptWriteOutputLineAction {
    Process,
    Limit,
    Oversized,
    InvalidUtf8,
    Malformed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionPromptWriteOutputLineInput {
    pub raw_length: usize,
    pub read_limit: usize,
    pub verify_limit: usize,
    pub utf8_valid: bool,
    pub json_valid: bool,
    pub shape_valid: bool,
    pub visible_user_message: bool,
    pub limit_reached: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionPromptWriteVerification {
    QueueFailed,
    NotAddressable,
    Ambiguous,
    PendingObserved,
    AwaitRollout,
}

pub fn resume_repair_action(
    repaired: bool,
    inspected_unrepairable: bool,
    unrepairable_found: bool,
) -> Result<SessionResumeRepairAction, KernelError> {
    Ok(if repaired {
        SessionResumeRepairAction::Continue
    } else if !inspected_unrepairable {
        SessionResumeRepairAction::InspectUnrepairable
    } else if unrepairable_found {
        SessionResumeRepairAction::Reject
    } else {
        SessionResumeRepairAction::Continue
    })
}

pub fn prompt_write_queue_plan(
    outcome: u8,
    queued: bool,
) -> Result<SessionPromptWriteQueuePlan, KernelError> {
    let action = match outcome {
        0 => SessionPromptWriteQueueAction::QueueFailed,
        1 => SessionPromptWriteQueueAction::NotAddressable,
        2 if queued => SessionPromptWriteQueueAction::PendingObserved,
        2 => SessionPromptWriteQueueAction::AwaitRollout,
        3 => SessionPromptWriteQueueAction::Ambiguous,
        _ => return Err(KernelError::InvalidInput),
    };
    Ok(SessionPromptWriteQueuePlan {
        retry: matches!(outcome, 0 | 1),
        action,
    })
}

pub fn prompt_write_process_role_allowed(
    role: SessionPromptWriteProcessRole,
    executable_matches: bool,
    command: u8,
    forbidden: bool,
    remote: bool,
) -> Result<bool, KernelError> {
    if command > 3 {
        return Err(KernelError::InvalidInput);
    }
    Ok(executable_matches
        && match role {
            SessionPromptWriteProcessRole::PlainProdex => command == 1 && !forbidden,
            SessionPromptWriteProcessRole::CodexWriter => command <= 2 && !remote,
        })
}

pub fn prompt_write_resolution_plan(
    targeted: bool,
    no_session: bool,
    retryable: bool,
) -> Result<SessionPromptWriteResolutionPlan, KernelError> {
    Ok(SessionPromptWriteResolutionPlan {
        stale: no_session && targeted,
        no_session: no_session && !targeted,
        retry: retryable,
    })
}

pub fn prompt_write_output_line_plan(
    input: SessionPromptWriteOutputLineInput,
) -> Result<SessionPromptWriteOutputLineAction, KernelError> {
    if [input.raw_length, input.read_limit, input.verify_limit]
        .into_iter()
        .any(|value| i64::try_from(value).is_err())
    {
        return Err(KernelError::InvalidInput);
    }
    Ok(if input.limit_reached {
        SessionPromptWriteOutputLineAction::Limit
    } else if input.raw_length > input.read_limit
        && (!input.visible_user_message || input.raw_length > input.verify_limit)
    {
        SessionPromptWriteOutputLineAction::Oversized
    } else if !input.utf8_valid {
        SessionPromptWriteOutputLineAction::InvalidUtf8
    } else if !input.json_valid || !input.shape_valid {
        SessionPromptWriteOutputLineAction::Malformed
    } else {
        SessionPromptWriteOutputLineAction::Process
    })
}

pub fn prompt_write_gap_text(reason: u8) -> Result<String, KernelError> {
    let reason = match reason {
        0 => "oversized_record",
        1 => "invalid_utf8",
        2 => "malformed_record",
        _ => return Err(KernelError::InvalidInput),
    };
    Ok(format!("output gap: {reason}; record omitted"))
}

pub fn prompt_write_verification_plan(
    action: SessionPromptWriteQueueAction,
) -> Result<SessionPromptWriteVerification, KernelError> {
    Ok(match action {
        SessionPromptWriteQueueAction::QueueFailed => SessionPromptWriteVerification::QueueFailed,
        SessionPromptWriteQueueAction::NotAddressable => {
            SessionPromptWriteVerification::NotAddressable
        }
        SessionPromptWriteQueueAction::Ambiguous => SessionPromptWriteVerification::Ambiguous,
        SessionPromptWriteQueueAction::PendingObserved => {
            SessionPromptWriteVerification::PendingObserved
        }
        SessionPromptWriteQueueAction::AwaitRollout => SessionPromptWriteVerification::AwaitRollout,
    })
}

pub fn prompt_write_endpoint_mode(
    app_server_command: bool,
    inline_listen: bool,
    separate_listen: bool,
    separate_value_present: bool,
) -> Result<u8, KernelError> {
    Ok(
        match (
            app_server_command,
            inline_listen,
            separate_listen,
            separate_value_present,
        ) {
            (true, true, false, _) => 1,
            (true, false, true, true) => 2,
            _ => 0,
        },
    )
}

#[cfg(test)]
#[path = "session_cli_policy/tests.rs"]
mod tests;
