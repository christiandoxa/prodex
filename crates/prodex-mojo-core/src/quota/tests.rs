use super::*;

#[cfg(all(test, feature = "mojo-quota"))]
#[test]
fn quota_model_policy_kernel_preserves_expected_contracts() {
    const { assert!(crate::MOJO_REQUIRED) };
    assert_eq!(plan_capacity_pressure_scale_bps(" Pro-20x "), Ok(2_000));
    assert_eq!(scale_quota_pressure_for_plan(-10, 5_000), Ok(-5));
    assert_eq!(
        quota_report_compare(0, true, false, 1, 0, 0, 0, "", "", "", "", "", "", "", "",).unwrap(),
        -1
    );
    assert_eq!(
        quota_report_compare(
            1, false, false, 0, 0, 10, 20, "", "", "", "", "", "", "", "",
        )
        .unwrap(),
        -1
    );
    assert_eq!(
        quota_report_compare(
            2, false, false, 0, 0, 0, 0, " Beta ", "alpha", "", "", "", "", "", "",
        )
        .unwrap(),
        1
    );
    assert_eq!(
        quota_report_compare(
            3, false, false, 0, 0, 0, 0, "", "", " ZZZ ", "aaa", "", "", "", "",
        )
        .unwrap(),
        1
    );
    assert_eq!(
        quota_report_compare(
            4, false, false, 0, 0, 0, 0, "", "", "", "", " ALPHA ", "alpha", "", "",
        )
        .unwrap(),
        0
    );
}

#[cfg(all(test, feature = "mojo-quota"))]
#[test]
fn quota_report_sort_projection_is_mojo_authoritative() {
    const { assert!(crate::MOJO_REQUIRED) };
    assert_eq!(
        quota_report_sort_projection(
            QUOTA_REPORT_PROJECTION_OPENAI,
            true,
            false,
            Some(40),
            Some(20),
        ),
        Ok(QuotaReportSortProjection {
            status_rank: 0,
            reset_epoch: Some(20),
        })
    );
    assert_eq!(
        quota_report_sort_projection(QUOTA_REPORT_PROJECTION_EXTERNAL, false, true, None, None,),
        Ok(QuotaReportSortProjection {
            status_rank: 0,
            reset_epoch: None,
        })
    );
    assert_eq!(
        quota_report_sort_projection(QUOTA_REPORT_PROJECTION_ERROR, true, true, None, None,)
            .unwrap()
            .status_rank,
        2
    );
    assert_eq!(
        quota_report_sort_projection(99, false, false, None, None),
        Err(crate::MojoError::InvalidInput)
    );
}

#[cfg(all(test, feature = "mojo-quota"))]
#[test]
fn quota_window_text_abi_preserves_numeric_unicode_and_missing_boundaries() {
    assert_eq!(
        quota_window_status_display(QuotaWindowDisplayInput {
            label: "週次",
            used_percent: Some(i64::MIN),
            reset: Some("🕘"),
        })
        .unwrap(),
        "週次: 100% left (-9223372036854775808% used), resets 🕘"
    );
    assert_eq!(
        quota_window_details_display(Some(i64::MAX), "-").unwrap(),
        "0% left (9223372036854775807% used), resets -"
    );
    assert_eq!(
        quota_window_pair_display(
            Some(QuotaWindowDisplayInput {
                label: "5h",
                used_percent: None,
                reset: Some("-"),
            }),
            Some(QuotaWindowDisplayInput {
                label: "weekly",
                used_percent: Some(20),
                reset: None,
            }),
            true,
        )
        .unwrap(),
        "5h ? | weekly 80%"
    );
    assert_eq!(
        quota_reset_summary_display(Some(QuotaResetWindowDisplayInput { reset: None }), None,)
            .unwrap(),
        "5h unknown | weekly unavailable"
    );
}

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
