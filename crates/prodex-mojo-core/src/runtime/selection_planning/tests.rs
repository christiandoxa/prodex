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
        assert!(waitable_candidate_eligible(WaitableCandidateMode::ColdStart, base).unwrap());
        assert!(
            !waitable_candidate_eligible(
                WaitableCandidateMode::ColdStart,
                WaitableCandidateInput {
                    hard_limited: true,
                    ..base
                },
            )
            .unwrap()
        );
        assert!(
            waitable_candidate_eligible(
                WaitableCandidateMode::Waitable,
                WaitableCandidateInput {
                    hard_limited: true,
                    ..base
                },
            )
            .unwrap()
        );
        assert!(waitable_candidate_eligible(WaitableCandidateMode::Relieved, base).unwrap());
        assert!(
            !waitable_candidate_eligible(
                WaitableCandidateMode::Relieved,
                WaitableCandidateInput {
                    quota_blocked: true,
                    ..base
                },
            )
            .unwrap()
        );
        assert!(
            waitable_candidate_eligible(
                WaitableCandidateMode::RetryablePool,
                WaitableCandidateInput {
                    in_selection_backoff: true,
                    health_penalized: true,
                    hard_limited: true,
                    ..base
                },
            )
            .unwrap(),
            "transient backoff, health, and local load must not make a quota-positive profile terminal"
        );
        assert!(
            !waitable_candidate_eligible(
                WaitableCandidateMode::RetryablePool,
                WaitableCandidateInput {
                    quota_blocked: true,
                    ..base
                },
            )
            .unwrap()
        );
        assert!(
            !waitable_candidate_eligible(
                WaitableCandidateMode::RetryablePool,
                WaitableCandidateInput {
                    auth_failure_active: true,
                    ..base
                },
            )
            .unwrap()
        );
        assert!(
            !waitable_candidate_eligible(
                WaitableCandidateMode::RetryablePool,
                WaitableCandidateInput {
                    auth_compatible: false,
                    ..base
                },
            )
            .unwrap()
        );
    }
}

#[cfg(test)]
mod quota_selection_tests {
    use super::super::*;

    fn input(
        route_kind: i64,
        five_hour_status: i64,
        weekly_status: i64,
        quota_band: i64,
        quota_source_present: bool,
        responses_critical_floor_percent: i64,
    ) -> QuotaSelectionPolicyInput {
        QuotaSelectionPolicyInput {
            route_kind,
            five_hour_status,
            weekly_status,
            quota_band,
            quota_source_present,
            responses_critical_floor_percent,
        }
    }

    #[test]
    fn quota_selection_policy_keeps_authoritative_window_contract() {
        let healthy = input(0, 0, 0, 0, true, 10);
        assert_eq!(
            quota_selection_policy(QUOTA_SELECTION_MODE_PRECOMMIT_FLOOR, healthy).unwrap(),
            10
        );
        assert_eq!(
            quota_selection_policy(QUOTA_SELECTION_MODE_SUMMARY_ALLOWS, healthy).unwrap(),
            1
        );

        for (status, usable) in [(0, 1), (1, 1), (2, 1), (3, 0), (4, 0)] {
            assert_eq!(
                quota_selection_policy(
                    QUOTA_SELECTION_MODE_WINDOW_USABLE,
                    input(0, status, 0, 0, false, 10),
                )
                .unwrap(),
                usable
            );
        }

        let critical = input(0, 2, 0, 2, true, 10);
        assert_eq!(
            quota_selection_policy(QUOTA_SELECTION_MODE_PRECOMMIT_REASON, critical).unwrap(),
            SOFT_AFFINITY_POLICY_ALLOWED
        );

        let weekly_exhausted = input(0, 0, 3, 3, true, 10);
        assert_eq!(
            quota_selection_policy(QUOTA_SELECTION_MODE_REJECTION_REASON, weekly_exhausted)
                .unwrap(),
            SOFT_AFFINITY_POLICY_QUOTA_EXHAUSTED
        );

        let five_hour_exhausted = input(0, 3, 0, 3, true, 10);
        assert_eq!(
            quota_selection_policy(QUOTA_SELECTION_MODE_PRECOMMIT_REASON, five_hour_exhausted)
                .unwrap(),
            SOFT_AFFINITY_POLICY_QUOTA_EXHAUSTED_BEFORE_SEND
        );

        let unknown = input(2, 4, 0, 4, false, 10);
        assert_eq!(
            quota_selection_policy(QUOTA_SELECTION_MODE_REJECTION_REASON, unknown).unwrap(),
            SOFT_AFFINITY_POLICY_QUOTA_WINDOWS_UNAVAILABLE
        );

        let compact = input(1, 0, 0, 0, true, 99);
        assert_eq!(
            quota_selection_policy(QUOTA_SELECTION_MODE_PRECOMMIT_FLOOR, compact).unwrap(),
            1
        );
    }
}

#[cfg(test)]
mod websocket_invalid_previous_response_tests {
    use super::super::*;

    #[test]
    fn websocket_invalid_previous_response_plan_preserves_recovery_precedence() {
        let reconnect =
            websocket_invalid_previous_response_plan(true, true, true, true, false).unwrap();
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

        let bound = websocket_invalid_previous_response_plan(true, true, true, true, true).unwrap();
        assert_eq!(
            bound.chain_reuse_reason,
            WebsocketChainReuseReason::BoundProfileAffinity
        );

        let unbound =
            websocket_invalid_previous_response_plan(true, true, false, false, false).unwrap();
        assert!(!unbound.recovery_signal);
        assert_eq!(
            unbound.chain_reuse_reason,
            WebsocketChainReuseReason::UnboundPreviousResponse
        );
        assert_eq!(
            unbound.action,
            WebsocketInvalidPreviousResponseAction::PassThrough
        );
    }
}

#[cfg(test)]
mod noncompact_failure_plan_tests {
    use super::super::*;

    #[test]
    fn noncompact_failure_plan_preserves_terminal_rotation_policy() {
        let rate_owned =
            noncompact_failure_plan(NoncompactFailureKind::RateLimited, true, false, false)
                .unwrap();
        assert!(!rate_owned.terminal);
        assert!(rate_owned.mark_backoff);
        assert!(rate_owned.clear_session);
        assert!(rate_owned.exclude_profile);
        assert!(rate_owned.store_last_failure);

        let retry_no_fallback =
            noncompact_failure_plan(NoncompactFailureKind::Retryable, false, false, false).unwrap();
        assert!(retry_no_fallback.terminal);
        assert!(retry_no_fallback.mark_backoff);
        assert!(retry_no_fallback.clear_session);

        let overload =
            noncompact_failure_plan(NoncompactFailureKind::Retryable, false, true, false).unwrap();
        assert!(!overload.terminal);
        assert!(overload.exclude_profile);
        assert!(!overload.last_failure_retryable);

        let transport_owned =
            noncompact_failure_plan(NoncompactFailureKind::Transport, true, false, false).unwrap();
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
    fn local_rejection_plan_preserves_backoff_before_probe_precedence() {
        assert_eq!(
            affinity_local_rejection_plan(true, false).unwrap(),
            AffinityLocalRejectionPlan::SelectionBackoff
        );
        assert_eq!(
            affinity_local_rejection_plan(false, false).unwrap(),
            AffinityLocalRejectionPlan::RouteCircuitHalfOpenProbeWait
        );
        assert_eq!(
            affinity_local_rejection_plan(false, true).unwrap(),
            AffinityLocalRejectionPlan::None
        );
    }

    #[test]
    fn hard_binding_conflict_scalar_abi_preserves_view_words_and_rejects_old_version() {
        let sentinel = "__conflict_雪__";
        let profiles = [
            super::super::super::RuntimeStringView {
                ptr: sentinel.as_ptr() as usize as u64,
                len: sentinel.len() as u64,
            },
            super::super::super::RuntimeStringView { ptr: 0, len: 0 },
            super::super::super::RuntimeStringView { ptr: 0, len: 0 },
            super::super::super::RuntimeStringView { ptr: 0, len: 0 },
        ];
        let mut output = -1_i64;
        let call = |version, mask, address, length, output: &mut i64| unsafe {
            prodex_runtime_affinity_binding_conflict_v2(
                version,
                profiles.as_ptr(),
                mask,
                0,
                address,
                length,
                output,
            )
        };
        assert_eq!(
            call(
                AFFINITY_BINDING_CONFLICT_ABI_VERSION,
                0,
                sentinel.as_ptr() as usize as u64,
                sentinel.len() as u64,
                &mut output
            ),
            0
        );
        assert_eq!(
            output, 0,
            "an empty affinity set must remain selectable on Win64"
        );
        assert_eq!(
            call(
                AFFINITY_BINDING_CONFLICT_ABI_VERSION,
                1,
                sentinel.as_ptr() as usize as u64,
                sentinel.len() as u64,
                &mut output
            ),
            0
        );
        assert_eq!(
            output, 1,
            "sentinel must cross the ABI without aggregate lowering"
        );
        assert_eq!(
            call(
                1,
                0,
                sentinel.as_ptr() as usize as u64,
                sentinel.len() as u64,
                &mut output
            ),
            1
        );
        assert_eq!(
            call(AFFINITY_BINDING_CONFLICT_ABI_VERSION, 0, 0, 1, &mut output),
            2
        );
        assert_eq!(
            call(
                AFFINITY_BINDING_CONFLICT_ABI_VERSION,
                0,
                sentinel.as_ptr() as usize as u64,
                u64::MAX,
                &mut output
            ),
            2
        );
    }

    #[test]
    fn hard_binding_conflict_mojo_matches_all_route_scoped_ownership_combinations() {
        const CONFLICT: &str = "__conflict_sentinel__";
        let names = [None, Some("alpha"), Some("beta"), Some(CONFLICT)];
        for route_kind in 0..=3_i64 {
            for strict in names {
                for pinned in names {
                    for turn_state in names {
                        for session in names {
                            let effective = [
                                strict,
                                pinned,
                                turn_state,
                                if route_kind == 1 { session } else { None },
                            ];
                            let mut owner = None;
                            let mut expected = false;
                            for candidate in effective.into_iter().flatten() {
                                if candidate == CONFLICT
                                    || owner.is_some_and(|name| name != candidate)
                                {
                                    expected = true;
                                }
                                if owner.is_none() {
                                    owner = Some(candidate);
                                }
                            }
                            assert_eq!(
                                affinity_binding_conflict(AffinityBindingConflictInput {
                                    route_kind,
                                    strict_affinity_profile: strict,
                                    pinned_profile: pinned,
                                    turn_state_profile: turn_state,
                                    session_profile: session,
                                    conflict_profile: CONFLICT,
                                }),
                                Ok(expected),
                                "route={route_kind}, strict={strict:?}, pinned={pinned:?}, turn={turn_state:?}, session={session:?}",
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn hard_binding_conflict_rejects_invalid_route_and_overlong_active_identity() {
        const CONFLICT: &str = "__conflict_sentinel__";
        let long = "x".repeat(4097);
        let base = AffinityBindingConflictInput {
            route_kind: 0,
            strict_affinity_profile: Some("alpha"),
            pinned_profile: None,
            turn_state_profile: None,
            session_profile: Some(&long),
            conflict_profile: CONFLICT,
        };
        assert_eq!(
            affinity_binding_conflict(base),
            Ok(false),
            "session must be ignored for Responses"
        );
        assert_eq!(
            affinity_binding_conflict(AffinityBindingConflictInput {
                route_kind: 1,
                ..base
            }),
            Err(MojoError::InvalidInput)
        );
        for route_kind in [-1, 4, i64::MAX] {
            assert_eq!(
                affinity_binding_conflict(AffinityBindingConflictInput { route_kind, ..base }),
                Err(MojoError::InvalidInput)
            );
        }
        assert_eq!(
            affinity_binding_conflict(AffinityBindingConflictInput {
                route_kind: 0,
                strict_affinity_profile: Some(&long),
                session_profile: None,
                ..base
            }),
            Err(MojoError::InvalidInput)
        );
    }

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
