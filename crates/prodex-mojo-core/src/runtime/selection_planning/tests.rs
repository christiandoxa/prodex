#[cfg(test)]
mod waitable_candidate_tests {
    use super::super::*;

    #[test]
    fn waitable_candidate_modes_preserve_expected_gate_semantics() {
        let base = WaitableCandidateInput {
            context_allowed: true,
            auth_compatible: true,
            supports_runtime: true,
            cached_probe_present: false,
            soft_limited: false,
            in_selection_backoff: false,
            auth_failure_active: false,
            health_penalized: false,
            hard_limited: false,
            snapshot_blocks: false,
            quota_blocked: false,
        };
        assert!(waitable_candidate_eligible(
            WaitableCandidateMode::ColdStart,
            base
        ));
        assert!(!waitable_candidate_eligible(
            WaitableCandidateMode::ColdStart,
            WaitableCandidateInput {
                hard_limited: true,
                ..base
            },
        ));
        assert!(waitable_candidate_eligible(
            WaitableCandidateMode::Waitable,
            WaitableCandidateInput {
                hard_limited: true,
                ..base
            },
        ));
        assert!(waitable_candidate_eligible(
            WaitableCandidateMode::Relieved,
            base
        ));
        assert!(!waitable_candidate_eligible(
            WaitableCandidateMode::Relieved,
            WaitableCandidateInput {
                quota_blocked: true,
                ..base
            },
        ));
        assert!(
            waitable_candidate_eligible(
                WaitableCandidateMode::RetryablePool,
                WaitableCandidateInput {
                    in_selection_backoff: true,
                    health_penalized: true,
                    hard_limited: true,
                    ..base
                },
            ),
            "transient backoff, health, and local load must not make a quota-positive profile terminal"
        );
        assert!(!waitable_candidate_eligible(
            WaitableCandidateMode::RetryablePool,
            WaitableCandidateInput {
                quota_blocked: true,
                ..base
            },
        ));
        assert!(!waitable_candidate_eligible(
            WaitableCandidateMode::RetryablePool,
            WaitableCandidateInput {
                auth_failure_active: true,
                ..base
            },
        ));
        assert!(!waitable_candidate_eligible(
            WaitableCandidateMode::RetryablePool,
            WaitableCandidateInput {
                auth_compatible: false,
                ..base
            },
        ));
    }
}

#[cfg(test)]
mod noncompact_failure_plan_tests {
    use super::super::*;

    #[test]
    fn noncompact_failure_plan_preserves_terminal_rotation_policy() {
        let rate_owned =
            noncompact_failure_plan(NoncompactFailureKind::RateLimited, true, false, false);
        assert!(!rate_owned.terminal);
        assert!(rate_owned.mark_backoff);
        assert!(rate_owned.clear_session);
        assert!(rate_owned.exclude_profile);
        assert!(rate_owned.store_last_failure);

        let retry_no_fallback =
            noncompact_failure_plan(NoncompactFailureKind::Retryable, false, false, false);
        assert!(retry_no_fallback.terminal);
        assert!(retry_no_fallback.mark_backoff);
        assert!(retry_no_fallback.clear_session);

        let overload =
            noncompact_failure_plan(NoncompactFailureKind::Retryable, false, true, false);
        assert!(!overload.terminal);
        assert!(overload.exclude_profile);
        assert!(!overload.last_failure_retryable);

        let transport_owned =
            noncompact_failure_plan(NoncompactFailureKind::Transport, true, false, false);
        assert!(!transport_owned.terminal);
        assert!(transport_owned.clear_session);
        assert!(transport_owned.exclude_profile);
        assert!(transport_owned.record_transport_failure);
    }
}

#[test]
fn continuation_recovery_matrix_keeps_generation_and_commit_boundaries() {
    use crate::runtime::{
        WebsocketChainReuseReason, WebsocketInvalidPreviousResponseAction,
        websocket_invalid_previous_response_recovery_plan,
    };

    let reconnect = websocket_invalid_previous_response_recovery_plan(
        true, true, true, true, false, true, false,
    )
    .unwrap();
    assert!(reconnect.recovery_signal);
    assert!(reconnect.crossed_transport_generation);
    assert_eq!(
        reconnect.chain_reuse_reason,
        WebsocketChainReuseReason::UpstreamReconnect
    );
    assert_eq!(
        reconnect.action,
        WebsocketInvalidPreviousResponseAction::FullContextRetry
    );

    let committed = websocket_invalid_previous_response_recovery_plan(
        true, true, true, true, false, true, true,
    )
    .unwrap();
    assert!(!committed.recovery_signal);
    assert_eq!(
        committed.action,
        WebsocketInvalidPreviousResponseAction::PassThrough
    );

    let unbound = websocket_invalid_previous_response_recovery_plan(
        true, true, false, false, false, true, false,
    )
    .unwrap();
    assert!(!unbound.recovery_signal);
    assert_eq!(
        unbound.chain_reuse_reason,
        WebsocketChainReuseReason::UnboundPreviousResponse
    );
}
