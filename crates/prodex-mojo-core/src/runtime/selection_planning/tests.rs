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

#[cfg(test)]
mod affinity_selection_tests {
    use super::super::*;

    #[test]
    fn affinity_plan_matches_profile_names_and_keeps_hard_affinity_precedence() {
        let base = AffinitySelectionInput {
            route_kind: 1,
            candidate_name: Some("owner"),
            strict_affinity_profile: Some("owner"),
            pinned_profile: Some("owner"),
            turn_state_profile: Some("owner"),
            session_profile: Some("owner"),
            trusted_previous_response_affinity: true,
            ..Default::default()
        };
        assert_eq!(affinity_selection_plan(base).unwrap().no_rotate_affinity, 1);
        assert_eq!(
            affinity_selection_plan(AffinitySelectionInput {
                strict_affinity_profile: None,
                ..base
            })
            .unwrap()
            .no_rotate_affinity,
            2
        );
        assert_eq!(
            affinity_selection_plan(AffinitySelectionInput {
                strict_affinity_profile: None,
                turn_state_profile: None,
                ..base
            })
            .unwrap()
            .no_rotate_affinity,
            3
        );
        assert_eq!(
            affinity_selection_plan(AffinitySelectionInput {
                strict_affinity_profile: None,
                pinned_profile: None,
                turn_state_profile: None,
                trusted_previous_response_affinity: false,
                ..base
            })
            .unwrap()
            .no_rotate_affinity,
            4
        );
        assert_eq!(
            affinity_selection_plan(AffinitySelectionInput {
                route_kind: 0,
                strict_affinity_profile: None,
                pinned_profile: None,
                turn_state_profile: None,
                trusted_previous_response_affinity: false,
                ..base
            })
            .unwrap()
            .no_rotate_affinity,
            0
        );
        assert_eq!(
            affinity_selection_plan(AffinitySelectionInput {
                candidate_name: Some("other"),
                ..base
            })
            .unwrap()
            .no_rotate_affinity,
            0
        );
    }

    #[test]
    fn affinity_plan_handles_empty_and_maximum_profile_names() {
        assert_eq!(
            affinity_selection_plan(AffinitySelectionInput {
                route_kind: 0,
                candidate_name: Some(""),
                strict_affinity_profile: Some(""),
                ..Default::default()
            })
            .unwrap()
            .no_rotate_affinity,
            1
        );

        let maximum = "x".repeat(AFFINITY_PROFILE_MAX_BYTES);
        assert_eq!(
            affinity_selection_plan(AffinitySelectionInput {
                route_kind: 0,
                candidate_name: Some(&maximum),
                strict_affinity_profile: Some(&maximum),
                ..Default::default()
            })
            .unwrap()
            .no_rotate_affinity,
            1
        );
        let oversized = "x".repeat(AFFINITY_PROFILE_MAX_BYTES + 1);
        assert_eq!(
            affinity_selection_plan(AffinitySelectionInput {
                route_kind: 0,
                candidate_name: Some(&oversized),
                strict_affinity_profile: Some(&oversized),
                ..Default::default()
            }),
            Err(MojoError::InvalidInput)
        );
        assert_eq!(
            affinity_selection_plan(AffinitySelectionInput {
                route_kind: 4,
                ..Default::default()
            }),
            Err(MojoError::InvalidInput)
        );
    }

    #[test]
    fn affinity_plan_rejects_malformed_profile_utf8_at_the_abi() {
        let malformed = [0xff_u8];
        let views = [
            super::super::super::RuntimeStringView {
                ptr: malformed.as_ptr() as usize as u64,
                len: malformed.len() as u64,
            },
            super::super::super::RuntimeStringView { ptr: 0, len: 0 },
            super::super::super::RuntimeStringView { ptr: 0, len: 0 },
            super::super::super::RuntimeStringView { ptr: 0, len: 0 },
            super::super::super::RuntimeStringView { ptr: 0, len: 0 },
            super::super::super::RuntimeStringView { ptr: 0, len: 0 },
        ];
        let mut output = [-1_i64; 8];
        let status = unsafe {
            super::super::prodex_runtime_affinity_selection_plan_v2(
                views.as_ptr(),
                0,
                1,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                output.as_mut_ptr(),
            )
        };
        assert_eq!(status, 2);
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
