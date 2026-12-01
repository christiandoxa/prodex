use crate::MojoError;

#[path = "selection_planning/websocket.rs"]
mod websocket;
pub use websocket::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitableCandidateMode {
    ColdStart,
    Waitable,
    Relieved,
    RetryablePool,
}

/// Cached profile facts projected for one quota last-chance candidate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LastChanceCandidateInput {
    pub route_kind: i64,
    pub context_allowed: bool,
    pub supports_runtime: bool,
    pub auth_compatible: bool,
    pub cached_probe_ready: bool,
    pub snapshot_blocks: bool,
    pub auth_failure_active: bool,
    pub backoff_kind: i64,
    pub fallback_skip_present: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WaitableCandidateInput {
    pub context_allowed: bool,
    pub auth_compatible: bool,
    pub supports_runtime: bool,
    pub cached_probe_present: bool,
    pub soft_limited: bool,
    pub in_selection_backoff: bool,
    pub auth_failure_active: bool,
    pub health_penalized: bool,
    pub hard_limited: bool,
    pub snapshot_blocks: bool,
    pub quota_blocked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoncompactFailureKind {
    RateLimited,
    Retryable,
    Unavailable,
    AuthFailed,
    Transport,
    LocalBlocked,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoncompactFailurePlan {
    pub terminal: bool,
    pub mark_backoff: bool,
    pub clear_session: bool,
    pub exclude_profile: bool,
    pub store_last_failure: bool,
    pub last_failure_retryable: bool,
    pub record_transport_failure: bool,
}

pub fn waitable_candidate_eligible(
    mode: WaitableCandidateMode,
    input: WaitableCandidateInput,
) -> bool {
    if !input.context_allowed || !input.supports_runtime || input.auth_failure_active {
        return false;
    }
    match mode {
        WaitableCandidateMode::RetryablePool => input.auth_compatible && !input.quota_blocked,
        _ if input.in_selection_backoff || input.health_penalized => false,
        WaitableCandidateMode::ColdStart => {
            input.auth_compatible
                && !input.cached_probe_present
                && !input.soft_limited
                && !input.hard_limited
                && !input.snapshot_blocks
        }
        WaitableCandidateMode::Waitable => !input.quota_blocked && input.hard_limited,
        WaitableCandidateMode::Relieved => !input.quota_blocked && !input.hard_limited,
    }
}

pub fn last_chance_candidate_eligible(input: LastChanceCandidateInput) -> Result<bool, MojoError> {
    if !(0..=3).contains(&input.route_kind) || input.backoff_kind < 0 {
        return Err(MojoError::InvalidOutput);
    }
    Ok(input.context_allowed
        && input.supports_runtime
        && input.auth_compatible
        && !input.cached_probe_ready
        && !input.snapshot_blocks
        && !input.auth_failure_active
        && !input.fallback_skip_present
        && matches!(input.backoff_kind, 0 | 1 | 2 | 4))
}

pub fn noncompact_failure_plan(
    failure_kind: NoncompactFailureKind,
    session_owned: bool,
    overload: bool,
    quota_fallback_available: bool,
) -> NoncompactFailurePlan {
    match failure_kind {
        NoncompactFailureKind::RateLimited | NoncompactFailureKind::Unavailable => {
            NoncompactFailurePlan {
                mark_backoff: true,
                clear_session: session_owned,
                exclude_profile: true,
                store_last_failure: true,
                ..Default::default()
            }
        }
        NoncompactFailureKind::Retryable => {
            let terminal = !overload && !quota_fallback_available;
            NoncompactFailurePlan {
                terminal,
                mark_backoff: true,
                clear_session: true,
                exclude_profile: !terminal,
                store_last_failure: !terminal,
                last_failure_retryable: !terminal && !overload,
                ..Default::default()
            }
        }
        NoncompactFailureKind::AuthFailed => NoncompactFailurePlan {
            clear_session: true,
            exclude_profile: true,
            store_last_failure: true,
            last_failure_retryable: true,
            ..Default::default()
        },
        NoncompactFailureKind::Transport => NoncompactFailurePlan {
            clear_session: session_owned,
            exclude_profile: true,
            record_transport_failure: true,
            ..Default::default()
        },
        NoncompactFailureKind::LocalBlocked => NoncompactFailurePlan {
            clear_session: true,
            exclude_profile: true,
            ..Default::default()
        },
    }
}

#[cfg(test)]
mod tests;
