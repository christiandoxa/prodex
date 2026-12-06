use super::*;
use crate::{AdditionalRateLimit, AuthSummary, QuotaReportProvider, RateLimitResetCreditsSummary};
use std::collections::BTreeMap;
use terminal_ui::text_width;

fn main_windows(
    five_hour_remaining: i64,
    five_hour_reset_at: i64,
    weekly_remaining: i64,
    weekly_reset_at: i64,
) -> UsageResponse {
    UsageResponse {
        email: None,
        plan_type: Some("plus".to_string()),
        rate_limit: Some(WindowPair {
            allowed: None,
            limit_reached: None,
            extra: BTreeMap::new(),
            primary_window: Some(UsageWindow {
                used_percent: Some(100 - five_hour_remaining),
                reset_at: Some(five_hour_reset_at),
                limit_window_seconds: Some(18_000),
            }),
            secondary_window: Some(UsageWindow {
                used_percent: Some(100 - weekly_remaining),
                reset_at: Some(weekly_reset_at),
                limit_window_seconds: Some(604_800),
            }),
        }),
        code_review_rate_limit: None,
        rate_limit_reset_credits: None,
        additional_rate_limits: Vec::new(),
    }
}

fn additional_limit(
    five_hour_remaining: i64,
    five_hour_reset_at: i64,
    weekly_remaining: i64,
    weekly_reset_at: i64,
) -> AdditionalRateLimit {
    AdditionalRateLimit {
        limit_id: None,
        limit_name: None,
        metered_feature: None,
        rate_limit: WindowPair {
            allowed: None,
            limit_reached: None,
            extra: BTreeMap::new(),
            primary_window: Some(UsageWindow {
                used_percent: Some(100 - five_hour_remaining),
                reset_at: Some(five_hour_reset_at),
                limit_window_seconds: Some(18_000),
            }),
            secondary_window: Some(UsageWindow {
                used_percent: Some(100 - weekly_remaining),
                reset_at: Some(weekly_reset_at),
                limit_window_seconds: Some(604_800),
            }),
        },
        allowed: None,
        limit_reached: None,
        extra: BTreeMap::new(),
    }
}

fn openai_report(name: &str, usage: UsageResponse) -> QuotaReport {
    QuotaReport {
        name: name.to_string(),
        active: false,
        provider: QuotaReportProvider::OpenAi,
        auth: AuthSummary {
            label: "chatgpt".to_string(),
            quota_compatible: true,
        },
        workspace_id: None,
        workspace_name: None,
        result: Ok(ProviderQuotaSnapshot::OpenAi(usage)),
        fetched_at: 1_700_000_000,
    }
}

#[test]
fn quota_report_does_not_emit_terminal_controls_from_auth_mode() {
    let mut report = openai_report("main", main_windows(75, 1_700_000_100, 80, 1_700_604_800));
    report.auth =
        crate::auth_summary_from_auth_text(r#"{"auth_mode":"personal\u001b[31mAccessToken"}"#);

    let rendered = render_quota_reports_with_layout(&[report], false, None, 160);

    assert!(
        !rendered.chars().any(|character| {
            character.is_control() && !matches!(character, '\n' | '\r' | '\t')
        }),
        "rendered quota output contains terminal controls: {rendered:?}"
    );
    assert!(rendered.contains("personal[31mAccessToken"), "{rendered}");
}

fn copilot_report(reset_date: Option<&str>) -> QuotaReport {
    QuotaReport {
        name: "copilot-main".to_string(),
        active: false,
        provider: QuotaReportProvider::Copilot,
        auth: AuthSummary {
            label: "copilot".to_string(),
            quota_compatible: false,
        },
        workspace_id: None,
        workspace_name: None,
        result: Ok(ProviderQuotaSnapshot::Copilot(CopilotQuotaInfo {
            login: Some("copilot-user".to_string()),
            access_type_sku: Some("free_limited_copilot".to_string()),
            copilot_plan: Some("individual".to_string()),
            limited_user_quotas: BTreeMap::from([
                ("chat".to_string(), 450),
                ("completions".to_string(), 4_000),
            ]),
            monthly_quotas: BTreeMap::from([
                ("chat".to_string(), 500),
                ("completions".to_string(), 4_000),
            ]),
            limited_user_reset_date: reset_date.map(str::to_string),
        })),
        fetched_at: 1_700_000_101,
    }
}

fn sorted_names_by(reports: &[QuotaReport], sort: QuotaReportSort) -> Vec<String> {
    sorted_quota_report_indexes_by(reports, sort)
        .into_iter()
        .map(|index| reports[index].name.clone())
        .collect()
}

#[path = "render/additional.rs"]
mod additional;
#[path = "render/model_capacity.rs"]
mod model_capacity;
#[path = "render/quota_pool.rs"]
mod quota_pool;
#[test]
fn labels_standard_windows() {
    assert_eq!(window_label(Some(17_700)), "5h");
    assert_eq!(window_label(Some(18_000)), "5h");
    assert_eq!(window_label(Some(604_800)), "weekly");
    assert_eq!(window_label(Some(2_592_000)), "monthly");
    assert_eq!(window_label(Some(i64::MIN)), "-9223372036854775808s");
    assert_eq!(window_label(Some(i64::MAX)), "9223372036854775807s");
}

#[test]
fn missing_main_window_does_not_block_available_window() {
    let usage = UsageResponse {
        email: None,
        plan_type: None,
        rate_limit: Some(WindowPair {
            allowed: None,
            limit_reached: None,
            extra: BTreeMap::new(),
            primary_window: Some(UsageWindow {
                used_percent: Some(20),
                reset_at: Some(1_700_000_000),
                limit_window_seconds: Some(18_000),
            }),
            secondary_window: None,
        }),
        code_review_rate_limit: None,
        rate_limit_reset_credits: None,
        additional_rate_limits: Vec::new(),
    };

    assert!(collect_blocked_limits(&usage, false).is_empty());
    assert_eq!(format_openai_quota_status(&usage), "Ready");
}

#[test]
fn missing_five_hour_window_does_not_block_available_weekly_window() {
    let usage = UsageResponse {
        email: None,
        plan_type: None,
        rate_limit: Some(WindowPair {
            allowed: None,
            limit_reached: None,
            extra: BTreeMap::new(),
            primary_window: None,
            secondary_window: Some(UsageWindow {
                used_percent: Some(0),
                reset_at: Some(1_700_259_200),
                limit_window_seconds: Some(604_800),
            }),
        }),
        code_review_rate_limit: None,
        rate_limit_reset_credits: None,
        additional_rate_limits: Vec::new(),
    };

    for plan in [
        "free",
        "plus",
        "pro",
        "team",
        "business",
        "enterprise",
        "edu",
        "future-openai-plan",
    ] {
        let mut plan_usage = usage.clone();
        plan_usage.plan_type = Some(plan.to_string());
        assert!(
            openai_quota_has_ready_limit(&plan_usage),
            "weekly-only quota should be ready for plan {plan}"
        );
        assert!(collect_blocked_limits(&plan_usage, false).is_empty());
    }
    let fields = quota_pool_summary_fields(&[openai_report("weekly-only", usage)]);
    assert!(fields.contains(&("Available".to_string(), "1/1 profile".to_string())));
    assert!(fields.contains(&(
        "Usable now".to_string(),
        "weekly 100% across 1 ready profile(s)".to_string(),
    )));
    assert!(fields.contains(&("5h remaining pool".to_string(), "Unavailable".to_string(),)));
}

#[test]
fn unknown_five_hour_usage_does_not_block_available_weekly_runtime() {
    let usage = UsageResponse {
        email: None,
        plan_type: Some("plus".to_string()),
        rate_limit: Some(WindowPair {
            allowed: None,
            limit_reached: None,
            extra: BTreeMap::new(),
            primary_window: Some(UsageWindow {
                used_percent: None,
                reset_at: None,
                limit_window_seconds: Some(18_000),
            }),
            secondary_window: Some(UsageWindow {
                used_percent: Some(1),
                reset_at: Some(1_700_259_200),
                limit_window_seconds: Some(604_800),
            }),
        }),
        code_review_rate_limit: None,
        rate_limit_reset_credits: None,
        additional_rate_limits: Vec::new(),
    };

    assert!(openai_quota_has_ready_limit(&usage));
    assert_eq!(format_openai_quota_status(&usage), "Ready");
    assert!(collect_blocked_limits(&usage, false).is_empty());
}

#[test]
fn unavailable_quota_is_not_reported_as_blocked() {
    let usage = UsageResponse {
        email: None,
        plan_type: Some("plus".to_string()),
        rate_limit: None,
        code_review_rate_limit: None,
        rate_limit_reset_credits: None,
        additional_rate_limits: Vec::new(),
    };

    assert_eq!(format_openai_quota_status(&usage), "Unavailable");
}

#[test]
fn openai_quota_status_uses_short_blocked_labels() {
    for (usage, expected) in [
        (
            main_windows(0, 1_700_001_800, 80, 1_700_259_200),
            "Blocked 5h",
        ),
        (
            main_windows(80, 1_700_001_800, 0, 1_700_259_200),
            "Blocked weekly",
        ),
    ] {
        assert_eq!(format_openai_quota_status(&usage), expected);
    }
    assert_eq!(
        format_quota_error_status("HTTP 401"),
        "Blocked unauthorized"
    );
    assert_eq!(
        format_quota_error_detail("HTTP 401 unauthorized"),
        "error: unauthorized"
    );
    assert_eq!(
        format_quota_error_status("quota unavailable in test"),
        "Error unavailable"
    );
    assert_eq!(
        format_quota_error_detail("quota unavailable in test"),
        "error: unavailable"
    );
    for (input, expected) in [
        ("HTTP 500 internal server error", "Error server"),
        ("dns lookup failed", "Error network"),
        ("invalid token in auth file", "Error invalid auth"),
        ("failed to parse quota json", "Error parse"),
        ("missing config.toml", "Error config"),
        ("proxy handshake failed", "Error proxy"),
        ("empty quota response body", "Error empty"),
        ("request cancelled", "Error cancelled"),
        ("", "Error unknown"),
    ] {
        assert_eq!(format_quota_error_status(input), expected);
    }
}

#[test]
fn compact_window_format_uses_scale_of_100() {
    let window = UsageWindow {
        used_percent: Some(37),
        reset_at: None,
        limit_window_seconds: Some(18_000),
    };

    assert_eq!(format_window_status_compact(&window), "5h 63%");
    assert!(format_window_status(&window).contains("63% left"));
    assert!(format_window_status(&window).contains("37% used"));
}

#[test]
fn openai_quota_renders_rate_limit_reset_credits() {
    let mut usage = main_windows(0, 1_700_001_800, 80, 1_700_259_200);
    usage.rate_limit_reset_credits = Some(RateLimitResetCreditsSummary {
        available_count: 2,
        ..Default::default()
    });

    let panel =
        render_profile_quota_snapshot("main", &ProviderQuotaSnapshot::OpenAi(usage.clone()));
    assert!(panel.contains("Reset credits"));
    assert!(panel.contains("2 available"));

    let overview =
        render_quota_reports_with_layout(&[openai_report("main", usage)], true, None, 160);
    assert!(overview.contains("reset credits: 2 available"));
}

#[test]
fn quota_reports_put_status_in_column_and_resets_on_left_detail_line() {
    let usage = main_windows(20, 1_700_001_800, 10, 1_700_259_200);

    let output = render_quota_reports_with_layout(&[openai_report("main", usage)], true, None, 100);
    let mut lines = output.lines();
    let header = lines.find(|line| line.contains("PROFILE")).expect("header");
    let row = lines.find(|line| line.contains("main ·")).expect("row");
    let resets = lines
        .find(|line| line.starts_with("resets:"))
        .expect("resets");

    assert!(header.contains("STATUS"));
    assert!(row.contains("Ready"));
    assert!(!output.contains("status: Ready"));
    assert!(resets.contains("5h"));
}

#[test]
fn profile_quota_render_contains_core_fields() {
    let usage = UsageResponse {
        email: Some("me@example.com".to_string()),
        plan_type: Some("plus".to_string()),
        rate_limit: None,
        code_review_rate_limit: None,
        rate_limit_reset_credits: None,
        additional_rate_limits: Vec::new(),
    };

    let rendered = render_profile_quota_with_width("main", &usage, 80);
    assert!(rendered.contains("Quota main"));
    assert!(rendered.contains("me@example.com"));
    assert!(rendered.contains("Unavailable"));
}

#[test]
fn profile_quota_detail_renders_precise_reset_windows() {
    let usage = main_windows(82, 1_700_001_800, 91, 1_700_259_200);
    let snapshot = ProviderQuotaSnapshot::OpenAi(usage);

    let compact = render_profile_quota_snapshot_with_detail("main", &snapshot, false);
    let detail = render_profile_quota_snapshot_with_detail("main", &snapshot, true);

    assert!(!compact.contains("Reset"));
    assert!(detail.contains("Reset"));
    assert!(detail.contains("5h"));
    assert!(detail.contains("weekly"));
}

#[test]
fn profile_quota_render_shows_monthly_workspace_limits() {
    let mut usage = main_windows(82, 1_700_001_800, 91, 1_700_259_200);
    usage.additional_rate_limits.push(AdditionalRateLimit {
        limit_id: None,
        limit_name: Some("Workspace credits".to_string()),
        metered_feature: Some("codex".to_string()),
        rate_limit: WindowPair {
            allowed: None,
            limit_reached: None,
            extra: BTreeMap::new(),
            primary_window: Some(UsageWindow {
                used_percent: Some(27),
                reset_at: Some(1_702_592_000),
                limit_window_seconds: Some(2_592_000),
            }),
            secondary_window: None,
        },
        allowed: None,
        limit_reached: None,
        extra: BTreeMap::new(),
    });

    let rendered = render_profile_quota_with_width("main", &usage, 120);

    assert!(rendered.contains("Workspace credits monthly"));
    assert!(rendered.contains("73% left"));
}

#[test]
fn quota_report_sort_modes_order_by_selected_columns() {
    let mut beta_usage = main_windows(90, 1_700_007_200, 95, 1_700_172_800);
    beta_usage.email = Some("alpha@example.com".to_string());
    beta_usage.plan_type = Some("basic".to_string());
    let mut alpha_usage = main_windows(90, 1_700_001_800, 95, 1_700_259_200);
    alpha_usage.email = Some("zeta@example.com".to_string());
    alpha_usage.plan_type = Some("plus".to_string());
    let mut reports = vec![
        openai_report("beta", beta_usage),
        openai_report("alpha", alpha_usage),
    ];
    reports[0].auth.label = "zzz".to_string();
    reports[1].auth.label = "aaa".to_string();
    reports[0].active = true;

    assert_eq!(
        sorted_names_by(&reports, QuotaReportSort::Current),
        vec!["beta", "alpha"]
    );
    assert_eq!(
        sorted_names_by(&reports, QuotaReportSort::Remaining),
        vec!["alpha", "beta"]
    );
    assert_eq!(
        sorted_names_by(&reports, QuotaReportSort::Profile),
        vec!["alpha", "beta"]
    );
    assert_eq!(
        sorted_names_by(&reports, QuotaReportSort::Auth),
        vec!["alpha", "beta"]
    );
    assert_eq!(
        sorted_names_by(&reports, QuotaReportSort::Account),
        vec!["beta", "alpha"]
    );
    assert_eq!(
        sorted_names_by(&reports, QuotaReportSort::Plan),
        vec!["beta", "alpha"]
    );
}

#[test]
fn quota_report_sort_projects_provider_status_and_reset_facts() {
    let external = |name: &str, available: Option<bool>| QuotaReport {
        name: name.to_string(),
        active: false,
        provider: QuotaReportProvider::Local,
        auth: AuthSummary {
            label: "external".to_string(),
            quota_compatible: false,
        },
        workspace_id: None,
        workspace_name: None,
        result: Ok(ProviderQuotaSnapshot::External(ExternalQuotaInfo {
            provider: "test".to_string(),
            account: None,
            plan: None,
            status: "ready".to_string(),
            main: "quota".to_string(),
            reset: None,
            available,
            details: Vec::new(),
        })),
        fetched_at: 1_700_000_000,
    };
    let reports = vec![
        external("blocked", Some(false)),
        external("ready", Some(true)),
        QuotaReport {
            name: "failed".to_string(),
            active: false,
            provider: QuotaReportProvider::Local,
            auth: AuthSummary {
                label: "external".to_string(),
                quota_compatible: false,
            },
            workspace_id: None,
            workspace_name: None,
            result: Err("unavailable".to_string()),
            fetched_at: 1_700_000_000,
        },
    ];

    assert_eq!(
        sorted_names_by(&reports, QuotaReportSort::Current),
        vec!["ready", "blocked", "failed"]
    );
}

#[test]
fn current_sort_places_blocked_weekly_below_blocked_five_hour() {
    let reports = vec![
        openai_report("ready", main_windows(80, 1_700_000_300, 70, 1_700_000_400)),
        openai_report(
            "weekly-blocked",
            main_windows(67, 1_700_000_100, 0, 1_700_000_050),
        ),
        openai_report(
            "five-hour-blocked",
            main_windows(0, 1_700_000_200, 84, 1_700_000_300),
        ),
    ];

    assert_eq!(
        sorted_names_by(&reports, QuotaReportSort::Current),
        vec!["ready", "five-hour-blocked", "weekly-blocked"]
    );
}

#[test]
fn quota_reports_respect_line_budget_while_preserving_sort_order() {
    let reports = vec![
        openai_report("blocked", main_windows(0, 1_700_003_600, 80, 1_700_086_400)),
        openai_report(
            "ready-late",
            main_windows(90, 1_700_007_200, 95, 1_700_172_800),
        ),
        QuotaReport {
            name: "error".to_string(),
            active: false,
            provider: QuotaReportProvider::OpenAi,
            auth: AuthSummary {
                label: "chatgpt".to_string(),
                quota_compatible: true,
            },
            workspace_id: None,
            workspace_name: None,
            result: Err("boom".to_string()),
            fetched_at: 1_700_000_000,
        },
        openai_report(
            "ready-early",
            main_windows(90, 1_700_001_800, 95, 1_700_259_200),
        ),
    ];

    let window = render_quota_reports_window_with_layout(&reports, false, Some(15), 90, 0, false);

    assert!(window.output.lines().count() <= 15);
    assert_eq!(window.total_profiles, 4);
    assert_eq!(
        window.hidden_after,
        window.total_profiles.saturating_sub(window.shown_profiles)
    );
    assert!(window.output.contains("ready-early"));
}

#[test]
fn quota_reports_window_supports_scroll_offset_and_hint() {
    let reports = vec![
        openai_report("blocked", main_windows(0, 1_700_003_600, 80, 1_700_086_400)),
        openai_report(
            "ready-late",
            main_windows(90, 1_700_007_200, 95, 1_700_172_800),
        ),
        QuotaReport {
            name: "error".to_string(),
            active: false,
            provider: QuotaReportProvider::OpenAi,
            auth: AuthSummary {
                label: "chatgpt".to_string(),
                quota_compatible: true,
            },
            workspace_id: None,
            workspace_name: None,
            result: Err("boom".to_string()),
            fetched_at: 1_700_000_000,
        },
        openai_report(
            "ready-early",
            main_windows(90, 1_700_001_800, 95, 1_700_259_200),
        ),
    ];

    let window = render_quota_reports_window_with_layout(&reports, false, Some(16), 100, 1, true);

    assert_eq!(window.start_profile, 1);
    assert_eq!(window.total_profiles, 4);
    assert_eq!(window.shown_profiles, 3);
    assert_eq!(window.hidden_before, 1);
    assert_eq!(window.hidden_after, 0);
    assert!(window.output.contains("ready-late"));
    assert!(window.output.contains("blocked"));
    assert!(window.output.contains("error"));
    assert!(!window.output.contains("ready-early"));
    assert!(window.output.contains("1 above"));
    assert!(window.output.contains("0 below"));
}

#[test]
fn quota_reports_detail_shows_workspace_for_all_openai_profiles() {
    let mut first_usage = main_windows(90, 1_700_007_200, 95, 1_700_172_800);
    first_usage.email = Some("same@example.com".to_string());
    let mut second_usage = main_windows(80, 1_700_003_600, 88, 1_700_086_400);
    second_usage.email = Some("same@example.com".to_string());
    let mut same_workspace_first_usage = main_windows(75, 1_700_003_600, 86, 1_700_086_400);
    same_workspace_first_usage.email = Some("same-workspace@example.com".to_string());
    let mut same_workspace_second_usage = main_windows(74, 1_700_003_600, 85, 1_700_086_400);
    same_workspace_second_usage.email = Some("same-workspace@example.com".to_string());
    let mut solo_usage = main_windows(70, 1_700_001_800, 78, 1_700_259_200);
    solo_usage.email = Some("solo@example.com".to_string());
    let mut reports = vec![
        openai_report("workspace-one", first_usage),
        openai_report("workspace-two", second_usage),
        openai_report("same-workspace-one", same_workspace_first_usage),
        openai_report("same-workspace-two", same_workspace_second_usage),
        openai_report("solo", solo_usage),
    ];
    reports[0].workspace_id = Some("acct_workspace_one_123456789".to_string());
    reports[0].workspace_name = Some("Personal".to_string());
    reports[1].workspace_id = Some("acct_workspace_two_987654321".to_string());
    reports[2].workspace_id = Some("acct_same_workspace".to_string());
    reports[3].workspace_id = Some("acct_same_workspace".to_string());
    reports[4].workspace_id = Some("acct_solo".to_string());

    let output = render_quota_reports_with_layout(&reports, true, None, 160);

    assert!(output.contains("workspace: Personal"));
    assert!(!output.contains("workspace: acct_workspa...456789"));
    assert!(output.contains("workspace: acct_workspa...654321"));
    assert!(output.contains("workspace: acct_same_workspace"));
    assert!(output.contains("workspace: acct_solo"));
}

#[test]
fn quota_reports_fit_requested_width_in_narrow_layout() {
    let reports = vec![
        openai_report(
            "ready-early",
            main_windows(90, 1_700_001_800, 95, 1_700_259_200),
        ),
        openai_report("blocked", main_windows(0, 1_700_003_600, 80, 1_700_086_400)),
    ];

    let output = render_quota_reports_with_layout(&reports, false, None, 72);

    assert!(output.lines().all(|line| text_width(line) <= 72));
}

#[test]
fn quota_reports_do_not_force_sixty_column_width() {
    let output = render_quota_reports_with_layout(
        &[openai_report(
            "表🙂profile",
            main_windows(90, 1_700_007_200, 95, 1_700_172_800),
        )],
        false,
        None,
        40,
    );

    assert!(output.lines().take(4).all(|line| text_width(line) <= 40));
}

include!("render/reset_message_fixtures.rs");

#[path = "render/provider.rs"]
mod provider;

#[test]
fn quota_report_pagination_kernel_clamps_extreme_scroll_and_respects_tight_height() {
    let reports = vec![
        openai_report("first", main_windows(90, 1_700_001_800, 95, 1_700_259_200)),
        openai_report("second", main_windows(70, 1_700_007_200, 80, 1_700_172_800)),
    ];
    let last =
        render_quota_reports_window_with_layout(&reports, false, None, 100, usize::MAX, true);
    assert_eq!(last.start_profile, 1);
    assert_eq!(last.total_profiles, 2);
    assert_eq!(last.hidden_before, 1);
    assert_eq!(last.shown_profiles, 1);
    assert_eq!(last.hidden_after, 0);
    assert!(last.output.contains("1 above"));

    let tiny =
        render_quota_reports_window_with_layout(&reports, false, Some(0), 80, usize::MAX, true);
    assert!(tiny.output.is_empty());
    assert_eq!(tiny.shown_profiles, 0);
    assert_eq!(tiny.start_profile, 1);
    assert_eq!(tiny.hidden_before, 1);
    assert_eq!(tiny.hidden_after, 1);

    let empty = render_quota_reports_window_with_layout(&[], false, None, 80, usize::MAX, true);
    assert_eq!(empty.total_profiles, 0);
    assert_eq!(empty.start_profile, 0);
    assert_eq!(empty.hidden_before, 0);
    assert_eq!(empty.hidden_after, 0);
    assert!(empty.output.contains("No quota profiles."));
}

#[test]
fn quota_report_max_scroll_matches_the_first_window_with_no_hidden_tail() {
    let mut reports = [
        openai_report(
            "a-short",
            main_windows(80, 1_700_007_200, 90, 1_700_172_800),
        ),
        openai_report(
            "表🙂 very long profile label that wraps on narrow terminals",
            main_windows(90, 1_700_001_800, 95, 1_700_259_200),
        ),
        copilot_report(Some("2023-11-16T00:00:00Z")),
    ];
    reports[1].workspace_name = Some("Workspace with a display name".to_string());

    for (detail, width, sort) in [
        (false, 100, QuotaReportSort::Remaining),
        (false, 28, QuotaReportSort::Profile),
        (true, 100, QuotaReportSort::Profile),
        (true, 28, QuotaReportSort::Remaining),
    ] {
        for max_lines in 0..=40 {
            let expected = (0..reports.len())
                .find(|&offset| {
                    render_quota_reports_window_with_sort(
                        &reports,
                        detail,
                        Some(max_lines),
                        width,
                        offset,
                        true,
                        sort,
                    )
                    .hidden_after
                        == 0
                })
                .unwrap_or(reports.len() - 1);
            assert_eq!(
                quota_report_max_scroll_offset(&reports, detail, max_lines, width, sort),
                expected,
                "detail={detail}, width={width}, max_lines={max_lines}, sort={sort:?}"
            );
        }
    }
}

#[test]
fn quota_report_sort_keeps_large_duplicate_sets_stable() {
    let report = |name: String, fetched_at: i64| QuotaReport {
        name,
        active: false,
        provider: QuotaReportProvider::Local,
        auth: AuthSummary {
            label: "external".to_string(),
            quota_compatible: false,
        },
        workspace_id: None,
        workspace_name: None,
        result: Ok(ProviderQuotaSnapshot::External(ExternalQuotaInfo {
            provider: "local".to_string(),
            account: None,
            plan: None,
            status: "unknown".to_string(),
            main: "unknown".to_string(),
            reset: None,
            available: None,
            details: Vec::new(),
        })),
        fetched_at,
    };
    let mut reports = (0..2_049_i64)
        .rev()
        .map(|index| report(format!("quota-{index:04}"), index))
        .collect::<Vec<_>>();
    // These rows compare equal in every sort mode and must retain original
    // input indices even after a large compiled heap-sort permutation.
    reports[7].name = "duplicate".to_string();
    reports[1_023].name = "duplicate".to_string();
    reports[2_048].name = "duplicate".to_string();
    for mode in [
        QuotaReportSort::Current,
        QuotaReportSort::Remaining,
        QuotaReportSort::Profile,
        QuotaReportSort::Auth,
        QuotaReportSort::Account,
        QuotaReportSort::Plan,
    ] {
        let indices = sorted_quota_report_indexes_by(&reports, mode);
        assert_eq!(indices.len(), reports.len(), "mode {mode:?}");
        let mut seen = vec![false; reports.len()];
        for index in indices.iter().copied() {
            assert!(!std::mem::replace(&mut seen[index], true));
        }
        let duplicates = indices
            .iter()
            .copied()
            .filter(|index| reports[*index].name == "duplicate")
            .collect::<Vec<_>>();
        assert_eq!(duplicates, vec![7, 1_023, 2_048], "mode {mode:?}");
    }
    let profile_indices = sorted_quota_report_indexes_by(&reports, QuotaReportSort::Profile);
    let names = profile_indices
        .iter()
        .map(|index| reports[*index].name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names.first(), Some(&"duplicate"));
    assert_eq!(names.last(), Some(&"quota-2048"));
}

#[path = "render/reset_credit_expiry.rs"]
mod reset_credit_expiry;
