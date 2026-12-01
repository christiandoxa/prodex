use super::*;

#[cfg(all(test, feature = "mojo-quota"))]
#[test]
fn model_capacity_observations_classify_unknown_exhausted_and_code_review_windows() {
    const { assert!(crate::MOJO_ACTIVE) };
    let input = OpenAiModelCapacityObservedInput {
        model_kind: QUOTA_MODEL_KIND_LUNA,
        regular_present: true,
        regular_ready: false,
        generic_ready: false,
        reserve_ready: false,
        regular_blocked: false,
        include_code_review: false,
    };
    let unknown = openai_model_capacity_plan_with_observations(
        input,
        OpenAiModelCapacityObservation {
            regular_primary_window_present: true,
            regular_primary_used_percent: None,
            regular_secondary_window_present: true,
            regular_secondary_used_percent: Some(40),
            ..OpenAiModelCapacityObservation::default()
        },
    )
    .expect("unknown window observation");
    assert_eq!(
        unknown,
        OpenAiModelCapacityPlan {
            selected_pair: QUOTA_MODEL_PAIR_REGULAR,
            ready: false,
            supports: true,
            unknown_luna_capacity: true,
        }
    );

    let exhausted = openai_model_capacity_plan_with_observations(
        input,
        OpenAiModelCapacityObservation {
            regular_primary_window_present: true,
            regular_primary_used_percent: None,
            regular_secondary_window_present: true,
            regular_secondary_used_percent: Some(100),
            ..OpenAiModelCapacityObservation::default()
        },
    )
    .expect("exhausted window observation");
    assert!(!exhausted.supports);
    assert!(!exhausted.unknown_luna_capacity);

    let code_review = openai_model_capacity_plan_with_observations(
        OpenAiModelCapacityObservedInput {
            include_code_review: true,
            ..input
        },
        OpenAiModelCapacityObservation {
            regular_primary_window_present: true,
            regular_primary_used_percent: Some(20),
            regular_secondary_window_present: true,
            regular_secondary_used_percent: Some(30),
            code_review_primary_used_percent: Some(100),
            ..OpenAiModelCapacityObservation::default()
        },
    )
    .expect("code-review window observation");
    assert!(!code_review.supports);
}

#[test]
fn quota_capacity_keeps_route_thresholds_and_admission_independent() {
    let input = QuotaCapacityInput {
        lane: QUOTA_CAPACITY_LANE_MAIN,
        pair_allowed: Some(true),
        outer_allowed: None,
        pair_limit_reached: None,
        outer_limit_reached: Some(false),
        rate_limit_reached_type: QuotaAdmissionValue::Null,
        camel_rate_limit_reached_type: QuotaAdmissionValue::Missing,
        spend_control_reached: QuotaAdmissionValue::False,
        camel_spend_control_reached: QuotaAdmissionValue::Missing,
        ordinary_usage_allowed: QuotaAdmissionValue::True,
        five_hour_used_percent: 95,
        five_hour_has_value: true,
        five_hour_reset_at: 1_000,
        weekly_used_percent: 84,
        weekly_has_value: true,
        weekly_reset_at: 1_600,
        primary_used_percent: 95,
        primary_has_value: true,
        secondary_used_percent: 84,
        secondary_has_value: true,
        scale_bps: 5_000,
        now: 0,
    };
    let expected = QuotaCapacityOutput {
        lane: QUOTA_CAPACITY_LANE_MAIN,
        five_hour_remaining: 5,
        weekly_remaining: 16,
        five_hour_status: 2,
        weekly_status: 0,
        pressure_band: 2,
        admission_allowed: true,
        pair_ready: true,
        any_window_exhausted: false,
        usable: true,
        routing_eligible: true,
        reserve_floor: 5,
        five_hour_pressure: 100_000,
        weekly_pressure: 50_000,
        total_pressure: 1_100_000,
    };
    assert_eq!(quota_capacity_batch(&[input], 0).unwrap(), [expected]);

    let blocked = QuotaCapacityInput {
        camel_rate_limit_reached_type: QuotaAdmissionValue::Other,
        ..input
    };
    let unknown = QuotaCapacityInput {
        weekly_has_value: false,
        scale_bps: 0,
        ..input
    };
    assert_eq!(
        quota_capacity_batch(&[blocked, unknown], 1).unwrap(),
        [
            QuotaCapacityOutput {
                pressure_band: 1,
                admission_allowed: false,
                usable: false,
                routing_eligible: false,
                total_pressure: 625_000,
                ..expected
            },
            QuotaCapacityOutput {
                weekly_remaining: 0,
                weekly_status: 4,
                pressure_band: 1,
                reserve_floor: 0,
                five_hour_pressure: 0,
                weekly_pressure: i64::MAX,
                total_pressure: i64::MAX,
                ..expected
            }
        ]
    );
    assert_eq!(
        quota_window_pressure(100, i64::MAX, i64::MAX),
        Ok(i64::MAX / 100)
    );
    assert!(matches!(
        quota_window_pressure(-1, 100, 0),
        Err(crate::MojoError::InvalidInput)
    ));
}
