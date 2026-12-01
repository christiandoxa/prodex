use super::*;

#[test]
fn openai_quota_deserializes_rate_limit_reset_credits() {
    let camel_usage: UsageResponse = serde_json::from_value(serde_json::json!({
        "email": "user@example.com",
        "plan_type": "plus",
        "rate_limit": null,
        "code_review_rate_limit": null,
        "rate_limit_reset_credits": {
            "availableCount": 3
        }
    }))
    .expect("usage response should deserialize reset credits");

    let camel_credits = camel_usage
        .rate_limit_reset_credits
        .as_ref()
        .expect("camel reset credits");
    assert_eq!(camel_credits.available_count, 3);

    let snake_usage: UsageResponse = serde_json::from_value(serde_json::json!({
        "rate_limit_reset_credits": {
            "available_count": 4
        }
    }))
    .expect("usage response should deserialize backend reset credits");

    let snake_credits = snake_usage
        .rate_limit_reset_credits
        .as_ref()
        .expect("snake reset credits");
    assert_eq!(snake_credits.available_count, 4);
}

#[test]
fn additional_rate_limit_preserves_admission_and_future_fields() {
    let usage: UsageResponse = serde_json::from_value(serde_json::json!({
        "plan_type": "plus",
        "rate_limit": null,
        "additional_rate_limits": [{
            "limit_id": "future_codex_special",
            "limit_name": "Future Special",
            "metered_feature": "future_feature",
            "rate_limit": {
                "allowed": false,
                "limit_reached": true,
                "primary_window": {"used_percent": 100, "reset_at": 123, "limit_window_seconds": 60},
                "secondary_window": null,
                "nested_future_field": [1, 2, 3]
            },
            "future_field": {"status": "unknown"}
        }]
    }))
    .expect("additional rate limit should deserialize");

    let additional = &usage.additional_rate_limits[0];
    assert_eq!(additional.limit_id.as_deref(), Some("future_codex_special"));
    assert_eq!(additional.rate_limit.allowed, Some(false));
    assert_eq!(additional.rate_limit.limit_reached, Some(true));
    assert!(!additional_rate_limit_is_usable(additional));
    assert_eq!(
        additional.extra.get("future_field"),
        Some(&serde_json::json!({"status": "unknown"}))
    );
    assert_eq!(
        additional.rate_limit.extra.get("nested_future_field"),
        Some(&serde_json::json!([1, 2, 3]))
    );

    let encoded = serde_json::to_value(&usage).expect("usage should serialize");
    assert_eq!(
        encoded["additional_rate_limits"][0]["future_field"]["status"],
        "unknown"
    );
}

#[cfg(feature = "mojo")]
#[test]
fn app_server_rate_limits_payload_keeps_regular_and_reserve_buckets_separate() {
    let usage: UsageResponse = serde_json::from_value(serde_json::json!({
        "accountId": "acct-luna",
        "ordinaryUsageAllowed": false,
        "rateLimitUpsell": { "banner_type": "luna_reserve" },
        "rateLimitsByLimitId": {
            "codex": {
                "limitId": "codex",
                "planType": "plus",
                "primary": {
                    "usedPercent": 100,
                    "windowDurationMins": 300,
                    "resetsAt": 1700003600
                },
                "secondary": {
                    "usedPercent": 0,
                    "windowDurationMins": 10080,
                    "resetsAt": 1700604800
                }
            },
            "base_model_inference": {
                "limitId": "base_model_inference",
                "limitName": "gpt-reserve",
                "normalModelSlug": "gpt-5.6-luna",
                "primary": {
                    "usedPercent": 0,
                    "windowDurationMins": 300,
                    "resetsAt": 1700007200
                },
                "secondary": {
                    "usedPercent": 10,
                    "windowDurationMins": 10080,
                    "resetsAt": 1700612000
                }
            }
        }
    }))
    .expect("app-server quota payload should deserialize");

    let regular = usage.rate_limit.as_ref().expect("regular quota");
    assert_eq!(usage.plan_type.as_deref(), Some("plus"));
    assert_eq!(regular.allowed, Some(false));
    assert_eq!(
        regular
            .primary_window
            .as_ref()
            .and_then(|window| window.limit_window_seconds),
        Some(18_000)
    );
    let reserve = usage
        .additional_rate_limits
        .iter()
        .find(|additional| additional.limit_id.as_deref() == Some("base_model_inference"))
        .expect("reserve bucket");
    assert_eq!(reserve.limit_name.as_deref(), Some("gpt-reserve"));
    assert_eq!(
        reserve.extra.get("normalModelSlug"),
        Some(&serde_json::json!("gpt-5.6-luna"))
    );
    assert_eq!(
        additional_rate_limit_model_slug(reserve),
        Some("gpt-5.6-luna")
    );
    assert!(additional_rate_limit_is_luna_reserve(reserve));
    assert!(openai_quota_has_ready_limit_for_model(
        &usage,
        Some("gpt-5.6-luna")
    ));
    assert_eq!(
        openai_effective_model_for_usage(&usage, Some("gpt-5.6-luna"), Some("acct-luna"), true,),
        Some("gpt-reserve")
    );
    let mut without_banner = usage.clone();
    without_banner
        .rate_limit
        .as_mut()
        .unwrap()
        .extra
        .remove("rateLimitUpsell");
    assert_eq!(
        openai_effective_model_for_usage(
            &without_banner,
            Some("gpt-5.6-luna"),
            Some("acct-luna"),
            true,
        ),
        Some("gpt-reserve"),
        "the explicit mapped gpt-reserve bucket is authoritative even when the upsell banner is omitted"
    );
    let mut ordinary_allowed = usage.clone();
    ordinary_allowed.rate_limit.as_mut().unwrap().allowed = Some(true);
    assert_eq!(
        openai_effective_model_for_usage(
            &ordinary_allowed,
            Some("gpt-5.6-luna"),
            Some("acct-luna"),
            true,
        ),
        None
    );
    let mut exhausted = usage.clone();
    exhausted.additional_rate_limits[0].limit_reached = Some(true);
    assert_eq!(
        openai_effective_model_for_usage(&exhausted, Some("gpt-5.6-luna"), Some("acct-luna"), true,),
        None
    );
    assert_eq!(
        openai_effective_model_for_usage(&usage, Some("gpt-5.6-sol"), Some("acct-luna"), true,),
        None
    );
    assert_eq!(
        openai_effective_model_for_usage(&usage, Some("gpt-5.6-luna"), Some("acct-other"), true,),
        None
    );
    assert!(!openai_quota_has_ready_limit_for_model(
        &usage,
        Some("gpt-luna-reserve")
    ));
    assert!(!openai_quota_has_ready_limit_for_model(
        &usage,
        Some("gpt-5.6-sol")
    ));
}

#[test]
fn indexed_rate_limits_keep_alias_precedence_and_deduplicate_existing_buckets() {
    let usage: UsageResponse = serde_json::from_value(serde_json::json!({
        "ordinary_usage_allowed": false,
        "ordinaryUsageAllowed": null,
        "rateLimitReachedType": false,
        "rateLimitsByLimitId": {
            "codex": {
                "planType": "  Plus  ",
                "primary": {"usedPercent": 20}
            },
            "  feature-bucket  ": {
                "limitId": " ",
                "limitName": "  Future  ",
                "meteredFeature": "  Feature  "
            },
            "Bucket-A": {"limitId": "bucket-a"},
            "bucket-B": {"limitId": "bucket-c"},
            "bucket-c": {"limitId": "bucket-c"}
        },
        "additionalRateLimits": [{"limitId": "BUCKET-A"}]
    }))
    .expect("indexed quota payload should deserialize");

    let main = usage.rate_limit.as_ref().expect("indexed Codex bucket");
    assert_eq!(usage.plan_type.as_deref(), Some("Plus"));
    assert_eq!(main.allowed, Some(false));
    assert_eq!(
        main.extra.get("ordinaryUsageAllowed"),
        Some(&serde_json::Value::Null)
    );
    assert_eq!(usage.additional_rate_limits.len(), 4);
    assert_eq!(
        usage.additional_rate_limits[1].limit_id.as_deref(),
        Some("  feature-bucket  ")
    );
    assert_eq!(
        usage.additional_rate_limits[1].limit_name.as_deref(),
        Some("Future")
    );
    assert_eq!(
        usage.additional_rate_limits[1].metered_feature.as_deref(),
        Some("Feature")
    );
    for limit in &usage.additional_rate_limits[2..] {
        assert_eq!(limit.limit_id.as_deref(), Some("bucket-c"));
    }
}

#[test]
fn usage_window_prefers_explicit_seconds_and_ignores_overflowing_minutes() {
    let pair: WindowPair = serde_json::from_str(
        r#"{
            "primary": {"limitWindowSeconds": 0, "windowDurationMins": 300},
            "secondary": {"windowDurationMins": 153722867280912931}
        }"#,
    )
    .expect("optional window durations should deserialize");
    assert_eq!(pair.primary_window.unwrap().limit_window_seconds, Some(0));
    assert_eq!(pair.secondary_window.unwrap().limit_window_seconds, None);
}

#[test]
fn unavailable_ordinary_permission_does_not_recover_from_percentages() {
    let usage: UsageResponse = serde_json::from_value(serde_json::json!({
        "ordinaryUsageAllowed": null,
        "rateLimits": {
            "primary": {
                "usedPercent": 0,
                "resetsAt": 1700003600,
                "windowDurationMins": 300
            },
            "secondary": {
                "usedPercent": 0,
                "resetsAt": 1700604800,
                "windowDurationMins": 10080
            }
        }
    }))
    .expect("unknown ordinary permission should deserialize");

    assert!(!openai_quota_has_ready_regular_limit(&usage));
    assert!(required_main_window_snapshot_at(&usage, "5h", 1_700_000_000).is_none());
    assert!(!openai_usage_supports_model(
        &usage,
        false,
        Some("gpt-5.3-codex")
    ));
}

#[test]
fn missing_usage_percent_stays_unknown_in_window_snapshot_and_json() {
    let usage: UsageResponse = serde_json::from_value(serde_json::json!({
        "rate_limit": {
            "primary_window": {
                "reset_at": 1700003600,
                "limit_window_seconds": 18000
            },
            "secondary_window": {
                "used_percent": 20,
                "reset_at": 1700604800,
                "limit_window_seconds": 604800
            }
        }
    }))
    .expect("partial quota payload should deserialize");

    assert!(required_main_window_snapshot_at(&usage, "5h", 1_700_000_000).is_none());
    assert_eq!(format_main_windows_compact(&usage), "5h ? | weekly 80%");
}
