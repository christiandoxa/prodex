#![cfg(feature = "mojo-runtime")]

use prodex_mojo_core::runtime::{
    ProfileBackoffMergeAction, ProfileHealthScoreInput, ProfileRecoveryCandidate,
    RUNTIME_PROFILE_SCHEDULE_MAX_COUNT, profile_backoff_merge_action, profile_backoff_sort_key,
    profile_backoff_update_should_retain, profile_circuit_half_open_seconds,
    profile_circuit_open_seconds, profile_health_coupling_score, profile_health_sort_key_batch,
    profile_recovery_plan_batch, profile_score_should_replace, profile_score_should_retain,
};

#[test]
fn half_open_circuit_timing_caps_exponential_delay() {
    for (score, base, maximum, expected) in [
        (0, 5, 60, 5),
        (4, 5, 60, 5),
        (5, 5, 60, 10),
        (7, 5, 60, 40),
        (u32::MAX, 10, 60, 60),
    ] {
        assert_eq!(
            profile_circuit_half_open_seconds(score, 4, base, maximum)
                .expect("valid half-open circuit input"),
            expected,
            "score={score}"
        );
    }
    assert!(profile_circuit_half_open_seconds(0, 4, 5, -1).is_err());
}

#[test]
fn reopen_circuit_saturates_at_the_legacy_exponent_boundary() {
    assert_eq!(profile_circuit_open_seconds(4, 61, 4, 62, 0, 60), Ok(0));
    assert_eq!(profile_circuit_open_seconds(4, 62, 4, 62, 0, 60), Ok(60));
}

#[test]
fn health_retention_and_half_open_timing_saturate_signed_extremes() {
    assert!(profile_score_should_retain(true, i64::MIN, i64::MIN, i64::MAX).unwrap());
    assert!(profile_backoff_update_should_retain(true, i64::MIN, i64::MIN, i64::MAX).unwrap());
    assert_eq!(
        profile_circuit_half_open_seconds(3, 0, i64::MAX, i64::MAX).unwrap(),
        i64::MAX
    );
}

#[test]
fn profile_health_batch_matches_boundary_expectations() {
    let inputs = [
        ProfileHealthScoreInput {
            global_score: 1,
            global_updated_at: 100,
            route_health_score: 2,
            route_health_updated_at: 100,
            route_bad_pairing_score: 3,
            route_bad_pairing_updated_at: 100,
            coupled_health_score: 4,
            coupled_health_updated_at: 100,
            coupled_bad_pairing_score: 2,
            coupled_bad_pairing_updated_at: 100,
            route_performance_score: 8,
            route_performance_updated_at: 100,
            coupled_performance_score: 4,
            coupled_performance_updated_at: 100,
        },
        ProfileHealthScoreInput {
            global_score: u32::MAX,
            global_updated_at: i64::MIN,
            route_health_score: 0,
            route_health_updated_at: i64::MAX,
            route_bad_pairing_score: 5,
            route_bad_pairing_updated_at: 99,
            coupled_health_score: 7,
            coupled_health_updated_at: 99,
            coupled_bad_pairing_score: 1,
            coupled_bad_pairing_updated_at: 99,
            route_performance_score: 9,
            route_performance_updated_at: 99,
            coupled_performance_score: 3,
            coupled_performance_updated_at: 99,
        },
    ];
    let actual =
        profile_health_sort_key_batch(&inputs, 102, 2, 4, 8).expect("valid profile health batch");
    assert_eq!(actual, [16, 18]);
}

#[test]
fn profile_health_batch_rejects_more_than_its_capacity() {
    let input = ProfileHealthScoreInput {
        global_score: 1,
        global_updated_at: 0,
        route_health_score: 0,
        route_health_updated_at: 0,
        route_bad_pairing_score: 0,
        route_bad_pairing_updated_at: 0,
        coupled_health_score: 0,
        coupled_health_updated_at: 0,
        coupled_bad_pairing_score: 0,
        coupled_bad_pairing_updated_at: 0,
        route_performance_score: 0,
        route_performance_updated_at: 0,
        coupled_performance_score: 0,
        coupled_performance_updated_at: 0,
    };
    let inputs = vec![input; 257];
    assert!(profile_health_sort_key_batch(&inputs, 0, 2, 4, 8).is_err());
}

#[test]
fn profile_health_coupling_saturates_before_halving() {
    assert_eq!(
        profile_health_coupling_score(u32::MAX, 100, u32::MAX, 100, 100, 2, 4),
        Ok(u32::MAX / 2),
    );
}

#[test]
fn profile_score_merge_keeps_a_clear_at_the_same_timestamp() {
    assert_eq!(
        profile_score_should_replace(Some((4, 10)), (0, 10)),
        Ok(true)
    );
    assert_eq!(
        profile_score_should_replace(Some((0, 10)), (4, 10)),
        Ok(false)
    );
    assert_eq!(
        profile_score_should_replace(Some((0, 10)), (4, 11)),
        Ok(true)
    );
}

#[test]
fn backoff_sort_key_uses_active_nonnegative_deadlines() {
    assert_eq!(
        profile_backoff_sort_key(Some(-1), Some(0), Some(4), -2),
        Ok((6, 0, 4, 0)),
    );
    assert_eq!(
        profile_backoff_sort_key(Some(10), Some(11), Some(20), 10),
        Ok((6, 11, 20, 0)),
    );
}

#[test]
fn backoff_merge_action_handles_missing_ties_and_signed_extremes() {
    for (existing, incoming, value_present, expected) in [
        (None, None, true, ProfileBackoffMergeAction::Insert),
        (
            None,
            Some(i64::MIN),
            true,
            ProfileBackoffMergeAction::Insert,
        ),
        (Some(10), Some(11), true, ProfileBackoffMergeAction::Insert),
        (Some(10), Some(10), true, ProfileBackoffMergeAction::Insert),
        (Some(11), Some(10), true, ProfileBackoffMergeAction::Keep),
        (
            Some(i64::MIN),
            Some(i64::MAX),
            true,
            ProfileBackoffMergeAction::Insert,
        ),
        (
            Some(i64::MAX),
            Some(i64::MIN),
            true,
            ProfileBackoffMergeAction::Keep,
        ),
        (
            Some(i64::MAX),
            Some(i64::MAX),
            false,
            ProfileBackoffMergeAction::Remove,
        ),
    ] {
        assert_eq!(
            profile_backoff_merge_action(existing, incoming, value_present)
                .expect("valid backoff update timestamps"),
            expected,
            "existing={existing:?} incoming={incoming:?} value_present={value_present}"
        );
    }
}

#[test]
fn recovery_batch_uses_latest_profile_blocker_and_earliest_eligible_profile() {
    let healthy = ProfileRecoveryCandidate {
        eligible: true,
        retry_until: None,
        transport_until: None,
        circuit_until: None,
    };
    let mut inputs = vec![healthy; RUNTIME_PROFILE_SCHEDULE_MAX_COUNT];
    inputs[0] = ProfileRecoveryCandidate {
        eligible: true,
        retry_until: Some(90),
        transport_until: Some(120),
        circuit_until: Some(80),
    };
    inputs[1] = ProfileRecoveryCandidate {
        eligible: true,
        retry_until: None,
        transport_until: Some(110),
        circuit_until: None,
    };
    inputs[2] = ProfileRecoveryCandidate {
        eligible: false,
        retry_until: Some(60),
        transport_until: None,
        circuit_until: None,
    };
    inputs[3] = ProfileRecoveryCandidate {
        eligible: true,
        retry_until: Some(49),
        transport_until: None,
        circuit_until: None,
    };
    inputs.push(ProfileRecoveryCandidate {
        eligible: true,
        retry_until: None,
        transport_until: None,
        circuit_until: Some(80),
    });

    let plan = profile_recovery_plan_batch(&inputs, 50).expect("valid recovery batch");
    assert_eq!(plan.can_clear.len(), inputs.len());
    assert_eq!(&plan.can_clear[..4], &[false, false, false, true]);
    assert!(!plan.can_clear[RUNTIME_PROFILE_SCHEDULE_MAX_COUNT]);
    assert_eq!(plan.earliest_recovery_at, Some(80));
}

#[test]
fn recovery_batch_preserves_eligibility_and_saturated_time_boundaries() {
    let now_values = [i64::MIN, -3, 0, 50, i64::MAX - 1, i64::MAX];
    for now in now_values {
        let options = [
            ProfileRecoveryCandidate {
                eligible: true,
                retry_until: None,
                transport_until: None,
                circuit_until: None,
            },
            ProfileRecoveryCandidate {
                eligible: false,
                retry_until: None,
                transport_until: None,
                circuit_until: None,
            },
            ProfileRecoveryCandidate {
                eligible: true,
                retry_until: Some(i64::MIN),
                transport_until: None,
                circuit_until: None,
            },
            ProfileRecoveryCandidate {
                eligible: true,
                retry_until: Some(i64::MAX),
                transport_until: None,
                circuit_until: None,
            },
            ProfileRecoveryCandidate {
                eligible: true,
                retry_until: Some(-1),
                transport_until: Some(100),
                circuit_until: Some(90),
            },
            ProfileRecoveryCandidate {
                eligible: false,
                retry_until: Some(i64::MAX),
                transport_until: Some(i64::MAX),
                circuit_until: None,
            },
            ProfileRecoveryCandidate {
                eligible: true,
                retry_until: Some(50),
                transport_until: Some(50),
                circuit_until: Some(50),
            },
        ];
        let inputs = (0..(RUNTIME_PROFILE_SCHEDULE_MAX_COUNT * 2 + 7))
            .map(|i| options[i % options.len()])
            .collect::<Vec<_>>();
        let plan = profile_recovery_plan_batch(&inputs, now).expect("valid batched candidates");
        assert_eq!(plan.can_clear.len(), inputs.len());
        let mut expected_earliest = None::<i64>;
        for (index, input) in inputs.iter().enumerate() {
            // Independent test-only contract oracle: a profile can clear only if
            // eligible and no backoff timestamp remains strictly after `now`.
            let next = [
                input.retry_until,
                input.transport_until,
                input.circuit_until,
            ]
            .into_iter()
            .flatten()
            .filter(|until| *until > now)
            .max();
            assert_eq!(
                plan.can_clear[index],
                input.eligible && next.is_none(),
                "index={index}, now={now}, input={input:?}"
            );
            if input.eligible
                && let Some(next) = next
            {
                expected_earliest = Some(expected_earliest.map_or(next, |before| before.min(next)));
            }
        }
        assert_eq!(plan.earliest_recovery_at, expected_earliest, "now={now}");
    }
    assert_eq!(
        profile_recovery_plan_batch(&[], 0).unwrap(),
        prodex_mojo_core::runtime::ProfileRecoveryBatchPlan {
            can_clear: vec![],
            earliest_recovery_at: None
        }
    );
}
