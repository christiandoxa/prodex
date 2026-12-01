use super::*;
use std::collections::BTreeMap;

#[test]
fn real_mojo_quota_smoke_calls_exported_c_abi() {
    assert_eq!(remaining_percent(Some(42)), 58);
}

#[test]
fn quota_panel_uses_the_first_nonempty_trimmed_line() {
    assert_eq!(
        first_line_of_error("\n\u{3000}first line\u{85}\r\nsecond"),
        "first line"
    );
    assert_eq!(first_line_of_error("\n\t\n"), "-");
}

#[test]
fn quota_window_renderer_routes_full_compact_and_reset_text_to_mojo() {
    let usage = UsageResponse {
        email: None,
        plan_type: Some("plus".to_string()),
        rate_limit: Some(WindowPair {
            allowed: None,
            limit_reached: None,
            extra: BTreeMap::new(),
            primary_window: Some(UsageWindow {
                used_percent: Some(i64::MIN),
                reset_at: None,
                limit_window_seconds: Some(18_000),
            }),
            secondary_window: Some(UsageWindow {
                used_percent: None,
                reset_at: Some(1_700_259_200),
                limit_window_seconds: Some(604_800),
            }),
        }),
        code_review_rate_limit: None,
        rate_limit_reset_credits: None,
        additional_rate_limits: Vec::new(),
    };

    assert_eq!(format_main_windows_compact(&usage), "5h 100% | weekly ?");
    assert_eq!(
        format_main_windows(&usage),
        format!(
            "5h: 100% left (-9223372036854775808% used), resets - | weekly: usage unknown, resets {}",
            format_reset_time(Some(1_700_259_200))
        )
    );
    assert_eq!(
        format_main_reset_summary(&usage),
        format!(
            "5h unknown | weekly {}",
            format_precise_reset_time(Some(1_700_259_200))
        )
    );
}

#[test]
fn gemini_renderer_uses_normalized_batch_results() {
    let info = |bucket: GeminiQuotaBucket| GeminiQuotaInfo {
        email: None,
        plan: None,
        project_id: None,
        buckets: vec![bucket],
    };

    let amount_only = info(GeminiQuotaBucket {
        remaining_amount: Some("50".to_string()),
        remaining_fraction: None,
        reset_time: None,
        token_type: None,
        model_id: Some("models/gemini-test".to_string()),
    });
    assert_eq!(
        format_gemini_bucket_summaries(&amount_only),
        vec!["gemini-test 50".to_string()]
    );
    assert_eq!(format_gemini_main_quota(&amount_only), "gemini 50");

    let invalid_amount_with_fraction = info(GeminiQuotaBucket {
        remaining_amount: Some("not-a-number".to_string()),
        remaining_fraction: Some(0.5),
        reset_time: None,
        token_type: None,
        model_id: Some("models/gemini-test".to_string()),
    });
    assert_eq!(
        format_gemini_bucket_summaries(&invalid_amount_with_fraction),
        vec!["gemini-test quota unknown".to_string()]
    );
    assert_eq!(
        format_gemini_main_quota(&invalid_amount_with_fraction),
        "gemini 50%"
    );

    let fraction_only = info(GeminiQuotaBucket {
        remaining_amount: None,
        remaining_fraction: Some(0.5),
        reset_time: None,
        token_type: None,
        model_id: Some("models/gemini-test".to_string()),
    });
    assert_eq!(
        format_gemini_bucket_summaries(&fraction_only),
        vec!["gemini-test 50/100".to_string()]
    );
}

#[test]
fn quota_capacity_keeps_unknown_reserve_non_routable() {
    let _compiled_core = prodex_mojo_core::MOJO_ACTIVE;
    let now = 1_700_000_000;
    let window_pair = |five_hour_remaining: i64,
                       five_hour_reset_at: i64,
                       weekly_remaining: i64,
                       weekly_reset_at: i64| WindowPair {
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
    };
    let mut usage = UsageResponse {
        email: None,
        plan_type: Some("plus".to_string()),
        rate_limit: Some(window_pair(0, now + 3_600, 0, now + 86_400)),
        code_review_rate_limit: None,
        rate_limit_reset_credits: None,
        additional_rate_limits: Vec::new(),
    };
    usage.additional_rate_limits.push(AdditionalRateLimit {
        limit_id: Some("luna-reserve".to_string()),
        limit_name: Some("Luna Reserve".to_string()),
        metered_feature: Some("future_reserve".to_string()),
        rate_limit: window_pair(88, now + 7_200, 97, now + 172_800),
        allowed: None,
        limit_reached: None,
        extra: BTreeMap::new(),
    });

    let candidates = crate::capacity::quota_capacity_candidates_for_usage_at(
        &usage,
        prodex_runtime_state::RuntimeRouteKind::Responses,
        now,
    )
    .expect("normalized capacity rows should classify");
    assert_eq!(candidates.len(), 2);
    assert_eq!(
        candidates[0].output.lane,
        prodex_mojo_core::quota::QUOTA_CAPACITY_LANE_MAIN
    );
    assert!(!candidates[0].output.routing_eligible);
    assert_eq!(
        candidates[1].output.lane,
        prodex_mojo_core::quota::QUOTA_CAPACITY_LANE_UNKNOWN_ADDITIONAL
    );
    assert!(candidates[1].output.usable);
    assert!(!candidates[1].output.routing_eligible);
    assert!(!openai_quota_has_ready_limit(&usage));
}
#[test]
fn quota_error_summary_preserves_precedence_and_original_unknown_text() {
    for (message, expected) in [
        ("quota unavailable", "unavailable"),
        ("missing server config", "config"),
        ("HTTP 503 timeout", "server"),
        ("request timed out", "timeout"),
        ("TLS proxy failure", "network"),
        ("proxy handshake", "proxy"),
        ("connection refused", "connection"),
        ("invalid token <redacted>", "invalid auth"),
        ("HTTP 429 rate limit", "rate limit"),
        ("invalid json decode", "parse"),
        ("empty response", "empty"),
        ("request cancelled", "cancelled"),
        ("HTTP 403 forbidden", "forbidden"),
        ("HTTP 404 not found", "not found"),
        (
            "opaque diagnostic: preserve original code",
            "opaque diagnostic: preserve original code",
        ),
        ("", "unknown"),
    ] {
        assert_eq!(
            format_quota_error_status(message),
            format!("Error {expected}")
        );
        assert_eq!(
            format_quota_error_detail(&format!("{message}\nignored")),
            format!(
                "error: {}",
                if message.is_empty() {
                    "ignored"
                } else {
                    expected
                }
            )
        );
    }
}

#[test]
fn quota_retry_text_grammar_and_ordinal_normalization_are_mojo_owned() {
    use prodex_mojo_core::quota::{QuotaRetryTimeCandidate, quota_retry_time_candidate};

    for (candidate, expected) in [
        (
            "5:08 PM",
            Some(QuotaRetryTimeCandidate::LocalClock("5:08 PM".to_string())),
        ),
        (
            "5:08 PM trailing",
            Some(QuotaRetryTimeCandidate::LocalClock("5:08 PM".to_string())),
        ),
        (
            "Mar 24th, 2026 2:04 AM",
            Some(QuotaRetryTimeCandidate::LocalDateTime(
                "Mar 24, 2026 2:04 AM".to_string(),
            )),
        ),
        (
            "Jan 1st, 2028 11:59 PM",
            Some(QuotaRetryTimeCandidate::LocalDateTime(
                "Jan 1, 2028 11:59 PM".to_string(),
            )),
        ),
        (
            "Sep 22nd, 2026 12:00 AM",
            Some(QuotaRetryTimeCandidate::LocalDateTime(
                "Sep 22, 2026 12:00 AM".to_string(),
            )),
        ),
        ("garbage", None),
        ("Mar unknown, 2026 2:04 AM", None),
    ] {
        assert_eq!(
            quota_retry_time_candidate(candidate).unwrap(),
            expected,
            "{candidate}"
        );
    }
    assert_eq!(quota_retry_time_candidate(&"a".repeat(8193)).unwrap(), None);
}

#[test]
fn quota_error_auth_failure_classification_preserves_watch_categories() {
    for (message, expected) in [
        ("HTTP 401 unauthorized", true),
        ("token invalidated", false),
        ("HTTP 503", false),
        ("", false),
    ] {
        assert_eq!(
            quota_error_auth_failure(message, false),
            expected,
            "message={message:?}"
        );
    }
    assert!(quota_error_auth_failure("TOKEN INVALIDATED", true));
}

#[test]
fn blocked_limit_status_prioritizes_the_most_urgent_exhausted_window() {
    let blocked = |message: &str| BlockedLimit {
        message: message.to_owned(),
    };
    for (messages, expected) in [
        (&["5h quota unknown"][..], "Unavailable"),
        (&["5h quota unknown", "custom exhausted bucket"], "Blocked"),
        (
            &["custom exhausted bucket", "WEEKLY Exhausted until Friday"],
            "Blocked weekly",
        ),
        (
            &["weekly exhausted", "5H EXHAUSTED until tomorrow"],
            "Blocked 5h",
        ),
        (&["weekly and 5h exhausted"], "Blocked 5h"),
        (&[], "Unavailable"),
    ] {
        let limits: Vec<_> = messages.iter().map(|message| blocked(message)).collect();
        assert_eq!(format_blocked_quota_status(&limits), expected);
    }
}
