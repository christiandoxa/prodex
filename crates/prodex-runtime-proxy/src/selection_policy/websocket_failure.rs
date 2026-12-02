use prodex_kernel::KernelError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeWebsocketChainReuseReason {
    UpstreamReconnect,
    BoundProfileAffinity,
    UnboundPreviousResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeWebsocketInvalidPreviousResponsePlan {
    pub recovery_signal: bool,
    pub crossed_transport_generation: bool,
    pub chain_reuse_reason: RuntimeWebsocketChainReuseReason,
}

pub fn runtime_websocket_invalid_previous_response_recovery_plan(
    previous_response_present: bool,
    session_present: bool,
    owner_matches: bool,
    owner_generation_present: bool,
    owner_generation_matches: bool,
    recovery_available: bool,
    stream_committed: bool,
) -> RuntimeWebsocketInvalidPreviousResponsePlan {
    let crossed_transport_generation = owner_generation_present && !owner_generation_matches;
    let chain_reuse_reason = if crossed_transport_generation {
        RuntimeWebsocketChainReuseReason::UpstreamReconnect
    } else if owner_matches {
        RuntimeWebsocketChainReuseReason::BoundProfileAffinity
    } else {
        RuntimeWebsocketChainReuseReason::UnboundPreviousResponse
    };
    RuntimeWebsocketInvalidPreviousResponsePlan {
        recovery_signal: previous_response_present
            && session_present
            && owner_matches
            && recovery_available
            && !stream_committed,
        crossed_transport_generation,
        chain_reuse_reason,
    }
}

/// Failure classes carried into WebSocket retry and affinity policy.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeWebsocketFailureClass {
    RateLimited = 0,
    AuthFailed = 1,
    Overloaded = 2,
    LocalSelectionBlocked = 3,
    QuotaBlocked = 4,
    TransportFailed = 5,
    PreviousResponseNotFound = 6,
    Rejected = 7,
}

/// Effects applied by the runtime after classifying a WebSocket failure.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeWebsocketFailureAction {
    PassThrough = 0,
    Rotate = 1,
    FullContextRetry = 2,
    RetryTransport = 3,
    ReuseWatchdog = 4,
    Continue = 5,
    Error = 6,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeWebsocketFailureDecisionPlan {
    pub action: RuntimeWebsocketFailureAction,
    pub mark_backoff: bool,
    pub exclude_profile: bool,
    pub clear_affinity: bool,
    pub retryable_failure: bool,
    pub record_rate_limit_failure: bool,
    pub record_overload_failure: bool,
    pub store_last_failure: bool,
    pub last_failure_retryable: bool,
    pub release_affinity: bool,
    pub terminal: bool,
    pub reset_retry_index: bool,
}

impl RuntimeWebsocketFailureDecisionPlan {
    fn new(action: RuntimeWebsocketFailureAction) -> Self {
        Self {
            action,
            mark_backoff: false,
            exclude_profile: false,
            clear_affinity: false,
            retryable_failure: false,
            record_rate_limit_failure: false,
            record_overload_failure: false,
            store_last_failure: false,
            last_failure_retryable: false,
            release_affinity: false,
            terminal: matches!(
                action,
                RuntimeWebsocketFailureAction::PassThrough | RuntimeWebsocketFailureAction::Error
            ),
            reset_retry_index: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeWebsocketFailureDecisionInput {
    pub failure_class: RuntimeWebsocketFailureClass,
    pub stream_committed: bool,
    pub hard_affinity: bool,
    pub affinity_releasable: bool,
    pub inflight_saturated: bool,
    pub full_context_retry_available: bool,
    pub quota_fallback_available: bool,
    pub direct_current_fallback: bool,
    pub reuse_existing_session: bool,
    pub precommit_transport_retry_allowed: bool,
    pub reset_retry_index: bool,
}

/// Select retry, terminal, and state effects after validating affinity.
pub fn runtime_websocket_failure_decision(
    input: RuntimeWebsocketFailureDecisionInput,
) -> Result<RuntimeWebsocketFailureDecisionPlan, KernelError> {
    use RuntimeWebsocketFailureAction as Action;
    use RuntimeWebsocketFailureClass as Class;
    use RuntimeWebsocketFailureDecisionPlan as Plan;

    if input.hard_affinity == input.affinity_releasable {
        return Err(KernelError::InvalidInput);
    }
    let class = input.failure_class;
    if input.stream_committed {
        let action = if class == Class::TransportFailed {
            Action::Error
        } else {
            Action::PassThrough
        };
        return Ok(Plan::new(action));
    }

    let plan = match class {
        Class::TransportFailed if input.reuse_existing_session => Plan::new(Action::ReuseWatchdog),
        Class::TransportFailed if input.precommit_transport_retry_allowed => {
            Plan::new(Action::RetryTransport)
        }
        Class::TransportFailed if input.hard_affinity && input.full_context_retry_available => {
            // Transport recovery requests release through its own affinity path.
            Plan {
                release_affinity: true,
                ..Plan::new(Action::FullContextRetry)
            }
        }
        Class::TransportFailed if input.hard_affinity => Plan::new(Action::PassThrough),
        Class::TransportFailed => Plan {
            exclude_profile: true,
            retryable_failure: true,
            store_last_failure: true,
            last_failure_retryable: true,
            ..Plan::new(Action::Rotate)
        },
        Class::LocalSelectionBlocked if input.inflight_saturated && input.affinity_releasable => {
            Plan {
                clear_affinity: true,
                release_affinity: true,
                reset_retry_index: input.reset_retry_index,
                ..Plan::new(Action::Continue)
            }
        }
        Class::LocalSelectionBlocked if input.inflight_saturated => Plan::new(Action::PassThrough),
        Class::LocalSelectionBlocked if input.affinity_releasable => Plan {
            mark_backoff: true,
            exclude_profile: true,
            ..Plan::new(Action::Rotate)
        },
        Class::LocalSelectionBlocked if input.full_context_retry_available => Plan {
            clear_affinity: true,
            release_affinity: true,
            reset_retry_index: input.reset_retry_index,
            ..Plan::new(Action::FullContextRetry)
        },
        Class::LocalSelectionBlocked | Class::Rejected | Class::PreviousResponseNotFound => {
            Plan::new(Action::PassThrough)
        }
        Class::QuotaBlocked if input.affinity_releasable && !input.quota_fallback_available => {
            Plan::new(Action::PassThrough)
        }
        Class::QuotaBlocked | Class::RateLimited | Class::AuthFailed | Class::Overloaded
            if input.affinity_releasable =>
        {
            Plan {
                mark_backoff: matches!(class, Class::RateLimited | Class::Overloaded)
                    || input.direct_current_fallback,
                exclude_profile: true,
                clear_affinity: true,
                retryable_failure: true,
                record_rate_limit_failure: class == Class::RateLimited,
                record_overload_failure: class == Class::Overloaded,
                store_last_failure: true,
                last_failure_retryable: matches!(class, Class::QuotaBlocked | Class::AuthFailed),
                release_affinity: true,
                ..Plan::new(Action::Rotate)
            }
        }
        Class::QuotaBlocked | Class::RateLimited | Class::AuthFailed | Class::Overloaded
            if input.full_context_retry_available =>
        {
            Plan {
                clear_affinity: true,
                release_affinity: true,
                ..Plan::new(Action::FullContextRetry)
            }
        }
        Class::QuotaBlocked | Class::RateLimited | Class::AuthFailed | Class::Overloaded => {
            Plan::new(Action::PassThrough)
        }
    };
    Ok(plan)
}

/// Whether a turn-state continuation can safely replay from full history.
pub fn runtime_websocket_turn_state_replay_candidate(
    previous_response_present: bool,
    turn_state_present: bool,
    turn_state_owner_matches: bool,
    compact_followup_present: bool,
    reconstructable_full_history: bool,
) -> bool {
    !previous_response_present
        && turn_state_present
        && turn_state_owner_matches
        && !compact_followup_present
        && reconstructable_full_history
}

/// Whether a WebSocket quota fallback must preserve context ownership.
pub fn runtime_websocket_context_constraint(
    previous_response_present: bool,
    requires_previous_response_affinity: bool,
    turn_state_present: bool,
    pinned_profile_present: bool,
    turn_state_profile_present: bool,
    compact_followup_present: bool,
) -> bool {
    previous_response_present
        || requires_previous_response_affinity
        || turn_state_present
        || pinned_profile_present
        || turn_state_profile_present
        || compact_followup_present
}
