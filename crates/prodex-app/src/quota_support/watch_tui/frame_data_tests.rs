use super::*;
use prodex_quota::QuotaReportProvider;
use prodex_quota::{AuthSummary, CopilotQuotaInfo, ExternalQuotaInfo, UsageResponse};

fn report(result: std::result::Result<ProviderQuotaSnapshot, String>) -> QuotaReport {
    QuotaReport {
        name: " profile ".to_string(),
        active: true,
        provider: QuotaReportProvider::OpenAi,
        auth: AuthSummary {
            label: "chatgpt".to_string(),
            quota_compatible: true,
        },
        workspace_name: Some(" \u{2003} ".to_string()),
        workspace_id: Some(" fake-workspace ".to_string()),
        result,
        fetched_at: 0,
    }
}

#[test]
fn quota_watch_rows_keep_workspace_before_credits_and_additional_limits() {
    let mut usage: UsageResponse = serde_json::from_value(serde_json::json!({
        "email": "\u{2003}test@example.com\u{3000}",
        "plan_type": " plus ",
    }))
    .unwrap();
    usage.rate_limit_reset_credits = Some(prodex_quota::RateLimitResetCreditsSummary {
        available_count: 2,
        next_expiry: prodex_quota::RateLimitResetCreditExpiry::Never,
    });
    usage
        .additional_rate_limits
        .push(prodex_quota::AdditionalRateLimit {
            limit_id: Some("extra-limit".into()),
            limit_name: Some("Extra".into()),
            metered_feature: None,
            rate_limit: prodex_quota::WindowPair::default(),
            allowed: Some(true),
            limit_reached: None,
            extra: Default::default(),
        });
    let reset = prodex_quota::format_main_reset_summary(&usage);
    let additional = prodex_quota::format_openai_additional_limit_summaries(&usage);
    let snapshot = ProviderQuotaSnapshot::OpenAi(usage);
    let report = report(Ok(snapshot));
    let row = build_all_quota_watch_tui_row(&report, true);
    assert_eq!(row.profile, " profile ");
    assert_eq!(row.current, "*");
    assert_eq!(row.auth, "chatgpt");
    assert_eq!(row.account, "test@example.com");
    assert_eq!(row.plan, "plus");
    assert!(row.detail.as_deref().unwrap().starts_with(&format!(
        "resets: {reset} | workspace: profile | reset credits: 2 available | next expiry: never"
    )));
    for limit in additional {
        assert!(
            row.detail
                .as_deref()
                .unwrap()
                .contains(&format!(" | {limit}"))
        );
    }
    assert!(
        build_all_quota_watch_tui_row(&report, false)
            .detail
            .is_none()
    );
}

#[test]
fn quota_watch_rows_keep_present_copilot_plan_and_error_detail() {
    for (plan, expected) in [(None, "fallback"), (Some(" \u{2003} "), "-")] {
        let snapshot = ProviderQuotaSnapshot::Copilot(CopilotQuotaInfo {
            login: None,
            access_type_sku: Some("fallback".to_string()),
            copilot_plan: plan.map(str::to_owned),
            limited_user_quotas: Default::default(),
            monthly_quotas: Default::default(),
            limited_user_reset_date: None,
        });
        let fields = quota_watch_profile_fields("now", &snapshot, false);
        let row = build_all_quota_watch_tui_row(&report(Ok(snapshot)), true);
        assert_eq!(row.plan, expected);
        assert_eq!(row.account, "-");
        assert_eq!(row.detail.as_deref(), Some("resets: unavailable"));
        assert_eq!(fields[4], ("Reset".to_string(), "unavailable".to_string()));
    }

    let row = build_all_quota_watch_tui_row(&report(Err("opaque \"diagnostic\" 🧭".into())), true);
    assert_eq!(
        row.detail.as_deref(),
        Some("error: opaque \"diagnostic\" 🧭")
    );
    assert_eq!(row.remaining, "-");
}

#[test]
fn external_quota_detail_preserves_reset_credit_separator_and_profile_text() {
    let reset = "  soon; reset credits: \u{2003} 2 left ";
    let snapshot = ProviderQuotaSnapshot::External(ExternalQuotaInfo {
        provider: "Example".to_string(),
        account: Some("test@example.com".to_string()),
        plan: None,
        status: "Ready".to_string(),
        main: "full".to_string(),
        reset: Some(reset.to_string()),
        available: None,
        details: Vec::new(),
    });
    let fields = quota_watch_profile_fields("now", &snapshot, true);
    assert_eq!(fields[4], ("Reset".to_string(), reset.to_string()));

    let row = build_all_quota_watch_tui_row(&report(Ok(snapshot)), true);
    assert_eq!(
        row.detail.as_deref(),
        Some("resets:   soon | reset credits: 2 left")
    );
}

#[test]
fn quota_live_profile_preserves_expiry_in_both_detail_modes() {
    use prodex_quota::{RateLimitResetCreditExpiry as Expiry, RateLimitResetCreditsSummary};
    for (count, expiry, suffix) in [
        (3, Expiry::At(1_792_693_425), None),
        (2, Expiry::Never, Some("2 available | next expiry: never")),
        (
            1,
            Expiry::Unavailable,
            Some("1 available | next expiry: unavailable"),
        ),
        (0, Expiry::At(1_792_693_425), Some("0 available")),
    ] {
        let credits = RateLimitResetCreditsSummary {
            available_count: count,
            next_expiry: expiry,
        };
        let expected = prodex_quota::format_reset_credits(&credits);
        if let Some(suffix) = suffix {
            assert_eq!(expected, suffix);
        }
        let mut usage: prodex_quota::UsageResponse =
            serde_json::from_value(serde_json::json!({})).unwrap();
        usage.rate_limit_reset_credits = Some(credits);
        let snapshot = ProviderQuotaSnapshot::OpenAi(usage);
        for detail in [false, true] {
            let fields = quota_watch_profile_fields("now", &snapshot, detail);
            let values = fields
                .iter()
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(values.matches(&expected).count(), 1);
            assert_eq!(values.contains("next expiry:"), count > 0);
        }
    }
    let usage = serde_json::from_value(serde_json::json!({})).unwrap();
    let fields = quota_watch_profile_fields("now", &ProviderQuotaSnapshot::OpenAi(usage), false);
    assert!(!fields.iter().any(|(label, _)| label == "Reset credits"));
}
