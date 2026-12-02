use super::*;

#[test]
fn official_rate_limit_reached_header_preserves_rate_limit_semantics() {
    let policy = runtime_http_error_policy_with_headers(
        429,
        br#"{"error":{"message":"Too Many Requests"}}"#,
        [(
            "X-Codex-Rate-Limit-Reached-Type",
            b"rate_limit_reached".as_slice(),
        )],
        RuntimeHttpErrorPhase::PreCommit,
    );
    assert_eq!(policy.class, RuntimeHttpErrorClass::RateLimited);
    assert_eq!(policy.action, RuntimeHttpErrorAction::RetryProfile);
    assert_eq!(policy.rule, Some("rate_limited"));
}

#[test]
fn official_rate_limit_header_overrides_the_generic_usage_limit_body() {
    let policy = runtime_http_error_policy_with_headers(
        429,
        br#"{"error":{"type":"usage_limit_reached","plan_type":"pro"}}"#,
        [(
            "X-Codex-Rate-Limit-Reached-Type",
            b"rate_limit_reached".as_slice(),
        )],
        RuntimeHttpErrorPhase::PreCommit,
    );
    assert_eq!(policy.class, RuntimeHttpErrorClass::RateLimited);
    assert_eq!(policy.action, RuntimeHttpErrorAction::RetryProfile);
    assert_eq!(policy.rule, Some("rate_limited"));
}

#[test]
fn official_workspace_limit_headers_are_quota_evidence() {
    for value in [
        "workspace_owner_credits_depleted",
        "workspace_member_credits_depleted",
        "workspace_owner_usage_limit_reached",
        "workspace_member_usage_limit_reached",
    ] {
        let policy = runtime_http_error_policy_with_headers(
            429,
            br#"{"error":{"message":"Too Many Requests"}}"#,
            [("x-codex-rate-limit-reached-type", value.as_bytes())],
            RuntimeHttpErrorPhase::PreCommit,
        );
        assert_eq!(policy.class, RuntimeHttpErrorClass::Quota, "{value}");
        assert_eq!(
            policy.action,
            RuntimeHttpErrorAction::RotateProfile,
            "{value}"
        );
    }
}

#[test]
fn unknown_rate_limit_reached_header_falls_back_to_retryable_429() {
    let policy = runtime_http_error_policy_with_headers(
        429,
        br#"{"error":{"message":"Too Many Requests"}}"#,
        [("X-Codex-Rate-Limit-Reached-Type", b"future_kind".as_slice())],
        RuntimeHttpErrorPhase::PreCommit,
    );
    assert_eq!(policy.class, RuntimeHttpErrorClass::RateLimited);
    assert_eq!(policy.action, RuntimeHttpErrorAction::RetryProfile);
    assert_eq!(policy.rule, Some("rate_limited"));
}

#[test]
fn workspace_exhaustion_header_overrides_generic_rate_limit_body() {
    let policy = runtime_http_error_policy_with_headers(
        429,
        br#"{"error":{"code":"rate_limit_exceeded","message":"retry later"}}"#,
        [(
            "X-Codex-Rate-Limit-Reached-Type",
            b"workspace_member_credits_depleted".as_slice(),
        )],
        RuntimeHttpErrorPhase::PreCommit,
    );
    assert_eq!(policy.class, RuntimeHttpErrorClass::Quota);
    assert_eq!(policy.action, RuntimeHttpErrorAction::RotateProfile);
}

#[test]
fn official_rate_limit_header_preserves_class_after_commit_without_retry() {
    for (value, class, rule) in [
        (
            "rate_limit_reached",
            RuntimeHttpErrorClass::RateLimited,
            "rate_limited",
        ),
        (
            "workspace_member_credits_depleted",
            RuntimeHttpErrorClass::Quota,
            "explicit_quota",
        ),
    ] {
        let policy = runtime_http_error_policy_with_headers(
            429,
            br#"{"error":{"message":"Too Many Requests"}}"#,
            [("X-Codex-Rate-Limit-Reached-Type", value.as_bytes())],
            RuntimeHttpErrorPhase::Committed,
        );
        assert_eq!(policy.class, class, "{value}");
        assert_eq!(
            policy.action,
            RuntimeHttpErrorAction::PassThrough,
            "{value}"
        );
        assert_eq!(policy.rule, Some(rule), "{value}");
    }
}

#[test]
fn rate_limit_header_ignores_invalid_values_without_disabling_base_429_retry() {
    for (status, value) in [
        (403, b"workspace_member_credits_depleted".as_slice()),
        (429, b"\xff".as_slice()),
    ] {
        let policy = runtime_http_error_policy_with_headers(
            status,
            br#"{"error":{"message":"Too Many Requests"}}"#,
            [("X-Codex-Rate-Limit-Reached-Type", value)],
            RuntimeHttpErrorPhase::PreCommit,
        );
        if status == 429 {
            assert_eq!(policy.class, RuntimeHttpErrorClass::RateLimited, "{status}");
            assert_eq!(
                policy.action,
                RuntimeHttpErrorAction::RetryProfile,
                "{status}"
            );
            assert_eq!(policy.rule, Some("rate_limited"), "{status}");
        } else {
            assert_eq!(policy.class, RuntimeHttpErrorClass::Other, "{status}");
            assert_eq!(
                policy.action,
                RuntimeHttpErrorAction::PassThrough,
                "{status}"
            );
            assert_eq!(policy.rule, None, "{status}");
        }
    }
}

#[test]
fn observed_upgrade_to_pro_usage_limit_rotates_on_403() {
    let body = br#"{"error":{"message":"You've hit your usage limit. Upgrade to Pro (https://chatgpt.com/explore/pro), visit https://chatgpt.com/codex/settings/usage to purchase more credits or try again at 5:08 PM."}}"#;
    let policy = runtime_http_error_policy(403, body, RuntimeHttpErrorPhase::PreCommit);
    assert_eq!(policy.class, RuntimeHttpErrorClass::Quota);
    assert_eq!(policy.action, RuntimeHttpErrorAction::RotateProfile);
}

#[test]
fn official_rate_limit_header_duplicate_selection_uses_unicode_kernel_presence_policy() {
    let header_name = "X-Codex-Rate-Limit-Reached-Type";
    let blank = "\u{2003}\t\u{3000}".as_bytes();
    let quota = "\u{2003}workspace_member_credits_depleted\u{3000}".as_bytes();
    let headers = [(header_name, blank), (header_name, quota)];
    let policy = runtime_http_error_policy_with_headers(
        429,
        br#"{"error":{"message":"Too Many Requests"}}"#,
        headers,
        RuntimeHttpErrorPhase::PreCommit,
    );
    assert_eq!(policy.class, RuntimeHttpErrorClass::Quota);
    assert_eq!(policy.action, RuntimeHttpErrorAction::RotateProfile);

    // The first nonblank matching header remains authoritative even if its
    // value is unknown; later quota evidence must not override it.
    let first = "future_kind".as_bytes();
    let policy = runtime_http_error_policy_with_headers(
        429,
        br#"{"error":{"message":"Too Many Requests"}}"#,
        [(header_name, first), (header_name, quota)],
        RuntimeHttpErrorPhase::PreCommit,
    );
    assert_eq!(policy.class, RuntimeHttpErrorClass::RateLimited);
    assert_eq!(policy.action, RuntimeHttpErrorAction::RetryProfile);
}
