use super::*;

#[test]
fn quota_pool_summary_selects_explicit_no_data_sections() {
    let fields = quota_pool_summary_fields(&[]);
    assert_eq!(
        fields
            .iter()
            .map(|(label, _)| label.as_str())
            .collect::<Vec<_>>(),
        [
            "Available",
            "Last Updated",
            "5h remaining pool",
            "Weekly remaining pool"
        ],
    );
    assert_eq!(fields[0].1, "0/0 profile");
    assert!(!fields.iter().any(|(label, _)| label == "Usable now"));
    assert!(!fields.iter().any(|(label, _)| label == "Remaining pool"));
}

#[test]
fn quota_pool_available_count_excludes_blocked_profiles() {
    let reports = vec![
        openai_report("ready", main_windows(80, 1_700_001_800, 95, 1_700_259_200)),
        openai_report("blocked", main_windows(0, 1_700_003_600, 80, 1_700_086_400)),
    ];

    let output = render_quota_reports_with_layout(&reports, true, None, 90);

    assert!(output.contains("Available:"));
    assert!(output.contains("1/2 profile"));
    assert!(output.contains("Usable now:"));
    assert!(output.contains("5h 80% | weekly 95% across 1 ready profile(s)"));
}

#[test]
fn openai_quota_pool_summary_handles_more_than_1024_profiles() {
    let reports = (0..1_025)
        .map(|index| {
            openai_report(
                &format!("profile-{index}"),
                main_windows(80, i64::MAX, 90, i64::MAX),
            )
        })
        .collect::<Vec<_>>();
    let fields = quota_pool_summary_fields(&reports);

    assert_eq!(
        fields[0],
        ("Available".to_string(), "1025/1025 profile".to_string())
    );
    assert_eq!(
        fields[2],
        (
            "Usable now".to_string(),
            "5h 82000% | weekly 92250% across 1025 ready profile(s)".to_string(),
        )
    );
    assert_eq!(
        fields[3],
        (
            "5h remaining pool".to_string(),
            "82000% across 1025 profile(s)".to_string(),
        )
    );
}

#[test]
fn main_quota_pool_counts_only_reports_with_remaining_capacity() {
    let absent = QuotaReport {
        name: "copilot-empty".to_string(),
        active: false,
        provider: QuotaReportProvider::Copilot,
        auth: AuthSummary {
            label: "copilot".to_string(),
            quota_compatible: false,
        },
        workspace_id: None,
        workspace_name: None,
        result: Ok(ProviderQuotaSnapshot::Copilot(CopilotQuotaInfo {
            login: None,
            access_type_sku: None,
            copilot_plan: None,
            limited_user_quotas: BTreeMap::new(),
            monthly_quotas: BTreeMap::new(),
            limited_user_reset_date: None,
        })),
        fetched_at: 1_700_000_200,
    };
    let failed = QuotaReport {
        name: "failed".to_string(),
        active: false,
        provider: QuotaReportProvider::Copilot,
        auth: AuthSummary {
            label: "copilot".to_string(),
            quota_compatible: false,
        },
        workspace_id: None,
        workspace_name: None,
        result: Err("unavailable".to_string()),
        fetched_at: 1_700_000_300,
    };
    let gemini = QuotaReport {
        name: "gemini-main".to_string(),
        active: false,
        provider: QuotaReportProvider::Gemini,
        auth: AuthSummary {
            label: "gemini".to_string(),
            quota_compatible: true,
        },
        workspace_id: None,
        workspace_name: None,
        result: Ok(ProviderQuotaSnapshot::Gemini(GeminiQuotaInfo {
            email: None,
            plan: None,
            project_id: None,
            buckets: vec![GeminiQuotaBucket {
                remaining_amount: None,
                remaining_fraction: Some(0.5),
                reset_time: None,
                token_type: None,
                model_id: Some("models/gemini-test".to_string()),
            }],
        })),
        fetched_at: 1_700_000_400,
    };

    let fields = quota_pool_summary_fields(&[copilot_report(None), gemini, absent, failed]);

    assert_eq!(
        fields[0],
        ("Available".to_string(), "3/4 profile".to_string())
    );
    assert_eq!(
        fields[2],
        (
            "Remaining pool".to_string(),
            "140% across 2 profile(s)".to_string(),
        )
    );
}

#[test]
fn main_quota_pool_handles_more_than_1024_profiles() {
    let reports = (0..1_025).map(|_| copilot_report(None)).collect::<Vec<_>>();
    let fields = quota_pool_summary_fields(&reports);
    assert_eq!(
        fields[2],
        (
            "Remaining pool".to_owned(),
            "92250% across 1025 profile(s)".to_owned(),
        ),
    );
}

#[test]
fn status_quota_summary_matches_expected_source_selection_and_aggregation() {
    let window = |remaining_percent, reset_at| {
        Some(QuotaPoolWindowInput {
            remaining_percent,
            reset_at,
        })
    };
    let inputs = [
        StatusQuotaProfileInput {
            quota_compatible: true,
            report_succeeded: true,
            cached_snapshot_usable: true,
            report_five_hour: window(80, 20),
            report_weekly: None,
            cached_five_hour: window(5, 1),
            cached_weekly: window(5, 1),
        },
        StatusQuotaProfileInput {
            quota_compatible: true,
            report_succeeded: false,
            cached_snapshot_usable: true,
            report_five_hour: None,
            report_weekly: None,
            cached_five_hour: window(40, 10),
            cached_weekly: window(70, i64::MAX),
        },
        StatusQuotaProfileInput {
            quota_compatible: true,
            report_succeeded: false,
            cached_snapshot_usable: false,
            report_five_hour: None,
            report_weekly: None,
            cached_five_hour: window(99, 1),
            cached_weekly: None,
        },
        StatusQuotaProfileInput {
            quota_compatible: false,
            report_succeeded: true,
            cached_snapshot_usable: false,
            report_five_hour: window(99, 1),
            report_weekly: window(99, 1),
            cached_five_hour: None,
            cached_weekly: None,
        },
        StatusQuotaProfileInput {
            quota_compatible: true,
            report_succeeded: true,
            cached_snapshot_usable: true,
            report_five_hour: None,
            report_weekly: None,
            cached_five_hour: window(99, 1),
            cached_weekly: window(99, 1),
        },
    ];
    let expected = StatusQuotaSummary {
        compatible_profiles: 4,
        unavailable_profiles: 2,
        live_profiles: 1,
        snapshot_profiles: 1,
        five_hour: StatusQuotaWindowAggregation {
            profiles: 2,
            total_remaining: 120,
            earliest_reset_at: Some(10),
        },
        weekly: StatusQuotaWindowAggregation {
            profiles: 1,
            total_remaining: 70,
            earliest_reset_at: None,
        },
    };

    assert_eq!(status_quota_summary_batch(&inputs).unwrap(), expected);
    assert_eq!(
        status_quota_summary_batch(&inputs.into_iter().rev().collect::<Vec<_>>()).unwrap(),
        expected
    );
}

#[test]
fn status_quota_summary_saturates_window_totals() {
    let input = |remaining_percent| StatusQuotaProfileInput {
        quota_compatible: true,
        report_succeeded: true,
        cached_snapshot_usable: false,
        report_five_hour: Some(QuotaPoolWindowInput {
            remaining_percent,
            reset_at: i64::MAX,
        }),
        report_weekly: None,
        cached_five_hour: None,
        cached_weekly: None,
    };
    let summary = status_quota_summary_batch(&[input(i64::MAX), input(1)]).unwrap();

    assert_eq!(summary.five_hour.profiles, 2);
    assert_eq!(summary.five_hour.total_remaining, i64::MAX);
    assert_eq!(summary.five_hour.earliest_reset_at, None);
}
