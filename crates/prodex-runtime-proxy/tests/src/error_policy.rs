use super::*;
use std::time::Duration;

#[path = "error_policy/generic_429.rs"]
mod generic_429_tests;
#[path = "error_policy/rate_limit_header.rs"]
mod rate_limit_header_tests;
#[path = "error_policy/signal.rs"]
mod signal_tests;

fn json_body(value: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&value).expect("test json should serialize")
}

fn explicit_quota_payload(code: &str, message: &str, shape: u8) -> serde_json::Value {
    match shape % 5 {
        0 => serde_json::json!({
            "error": {
                "code": code,
                "message": message,
            },
        }),
        1 => serde_json::json!({
            "error": {
                "type": code,
                "detail": message,
            },
        }),
        2 => serde_json::json!({
            "error": code,
            "message": message,
        }),
        3 => serde_json::json!({
            "error": {
                "status": code,
                "message": message,
            },
        }),
        4 => serde_json::json!({
            "outer": [
                {
                    "inner": {
                        "reason": code,
                        "message": message,
                    },
                },
            ],
        }),
        _ => unreachable!(),
    }
}

#[test]
fn codex_content_policy_errors_pass_through_without_quota_rotation() {
    for code in ["invalid_prompt", "bio_policy", "cyber_policy"] {
        let body = json_body(serde_json::json!({
            "type": "response.failed",
            "response": {
                "error": {
                    "code": code,
                    "message": "Content policy rejected this request."
                }
            }
        }));

        let policy = runtime_http_error_policy(429, &body, RuntimeHttpErrorPhase::PreCommit);

        assert_eq!(policy.class, RuntimeHttpErrorClass::Other, "{code}");
        assert_eq!(policy.action, RuntimeHttpErrorAction::PassThrough, "{code}");
        assert_eq!(policy.rule, None, "{code}");
        assert_eq!(policy.message, None, "{code}");
    }
}

#[test]
fn codex_policy_capacity_failure_is_not_account_quota() {
    for body in [
        br#"{"type":"response.failed","response":{"error":{"code":"policy_capacity_unavailable","message":"Policy-restricted capacity is unavailable. Please try again later."}}}"#.as_slice(),
        br#"{"type":"error","error":{"code":"policy_capacity_unavailable"}}"#.as_slice(),
    ] {
        for phase in [RuntimeHttpErrorPhase::PreCommit, RuntimeHttpErrorPhase::Committed] {
            let policy = runtime_stream_error_policy(body, phase);
            assert_eq!(policy.class, RuntimeHttpErrorClass::Other);
            assert_eq!(policy.action, RuntimeHttpErrorAction::PassThrough);
        }
    }

    let body =
        br#"{"error":{"code":"policy_capacity_unavailable","message":"This model is disabled."}}"#;
    for phase in [
        RuntimeHttpErrorPhase::PreCommit,
        RuntimeHttpErrorPhase::Committed,
    ] {
        let policy = runtime_http_error_policy(503, body, phase);
        assert_eq!(policy.class, RuntimeHttpErrorClass::Other);
        assert_eq!(policy.action, RuntimeHttpErrorAction::PassThrough);
    }

    let unrelated = br#"{"metadata":{"code":"policy_capacity_unavailable"},"error":{"code":"server_is_overloaded"}}"#;
    let policy = runtime_http_error_policy(503, unrelated, RuntimeHttpErrorPhase::PreCommit);
    assert_eq!(policy.class, RuntimeHttpErrorClass::Overload);
    assert_eq!(policy.action, RuntimeHttpErrorAction::RetryProfile);
}

#[test]
fn stream_error_policy_recovers_a_signal_after_an_invalid_json_prefix() {
    let body = br#"{truncated
  data: {"error":{"code":"insufficient_quota"}}
"#;
    for (phase, action) in [
        (
            RuntimeHttpErrorPhase::PreCommit,
            RuntimeHttpErrorAction::RotateProfile,
        ),
        (
            RuntimeHttpErrorPhase::Committed,
            RuntimeHttpErrorAction::PassThrough,
        ),
    ] {
        let policy = runtime_stream_error_policy(body, phase);
        assert_eq!(
            (policy.class, policy.action),
            (RuntimeHttpErrorClass::Quota, action)
        );
    }
}

#[test]
fn explicit_quota_payload_corpus_rotates_only_before_commit_for_supported_statuses() {
    for (code, message) in [
        ("insufficient_quota", "Quota exhausted"),
        ("credit_balance_exhausted", "Credit balance exhausted"),
        (
            "api_key_spend_limit_exceeded",
            "API key spend limit exceeded",
        ),
        (
            "organization_spend_limit_exceeded",
            "Organization spend limit exceeded",
        ),
        (
            "project_spend_limit_exceeded",
            "Project spend limit exceeded",
        ),
        ("quota_exhausted", "Quota exhausted"),
        ("quota_exceeded", "Quota exceeded"),
        ("resource_exhausted", "Resource exhausted"),
        ("usage_limit_reached", "Usage limit reached"),
        ("USAGE_LIMIT_REACHED", "Usage limit reached"),
        ("usage_not_included", "Workspace credits exhausted"),
        (
            "workspace_member_credits_depleted",
            "Workspace credits exhausted",
        ),
    ] {
        for shape in 0u8..9 {
            let body = json_body(explicit_quota_payload(code, message, shape));

            for status in [403, 429] {
                let precommit =
                    runtime_http_error_policy(status, &body, RuntimeHttpErrorPhase::PreCommit);
                if status == 429 && shape % 5 == 2 {
                    assert_eq!(precommit.class, RuntimeHttpErrorClass::RateLimited);
                    assert_eq!(precommit.action, RuntimeHttpErrorAction::RetryProfile);
                    assert_eq!(precommit.rule, Some("rate_limited"));
                    continue;
                }
                assert_eq!(precommit.class, RuntimeHttpErrorClass::Quota);
                assert_eq!(precommit.action, RuntimeHttpErrorAction::RotateProfile);
                assert_eq!(precommit.rule, Some("explicit_quota"));
                assert_eq!(precommit.message.as_deref(), Some(message));

                let committed =
                    runtime_http_error_policy(status, &body, RuntimeHttpErrorPhase::Committed);
                assert_eq!(committed.class, RuntimeHttpErrorClass::Quota);
                assert_eq!(committed.action, RuntimeHttpErrorAction::PassThrough);
                assert_eq!(committed.rule, Some("explicit_quota"));
                assert_eq!(committed.message.as_deref(), Some(message));
            }
        }
    }
}

#[test]
fn deactivated_workspace_rotates_only_before_commit_for_profile_statuses() {
    let body = json_body(serde_json::json!({
        "detail": {
            "code": "deactivated_workspace"
        }
    }));

    for status in [402, 403] {
        let precommit = runtime_http_error_policy(status, &body, RuntimeHttpErrorPhase::PreCommit);
        assert_eq!(precommit.class, RuntimeHttpErrorClass::ProfileUnavailable);
        assert_eq!(precommit.action, RuntimeHttpErrorAction::RotateProfile);
        assert_eq!(precommit.rule, Some("profile_unavailable"));
        assert_eq!(
            precommit.message.as_deref(),
            Some("Upstream Codex workspace is deactivated for this profile.")
        );

        let committed = runtime_http_error_policy(status, &body, RuntimeHttpErrorPhase::Committed);
        assert_eq!(committed.class, RuntimeHttpErrorClass::ProfileUnavailable);
        assert_eq!(committed.action, RuntimeHttpErrorAction::PassThrough);
        assert_eq!(committed.rule, Some("profile_unavailable"));
    }

    let generic_429 = runtime_http_error_policy(429, &body, RuntimeHttpErrorPhase::PreCommit);
    assert_eq!(generic_429.class, RuntimeHttpErrorClass::RateLimited);
    assert_eq!(generic_429.action, RuntimeHttpErrorAction::RetryProfile);
}

#[test]
fn http_error_policy_preserves_status_specific_rule_precedence() {
    let cases = [
        (
            429,
            serde_json::json!({
                "error": {
                    "code": "insufficient_quota",
                    "type": "rate_limit_exceeded",
                    "message": "multiple signals"
                }
            }),
            RuntimeHttpErrorClass::RateLimited,
            RuntimeHttpErrorAction::RetryProfile,
            "rate_limited",
        ),
        (
            403,
            serde_json::json!({
                "error": {
                    "code": "insufficient_quota",
                    "type": "deactivated_workspace",
                    "message": "multiple signals"
                }
            }),
            RuntimeHttpErrorClass::ProfileUnavailable,
            RuntimeHttpErrorAction::RotateProfile,
            "profile_unavailable",
        ),
        (
            503,
            serde_json::json!({
                "error": {
                    "code": "server_is_overloaded",
                    "message": "multiple signals"
                }
            }),
            RuntimeHttpErrorClass::Overload,
            RuntimeHttpErrorAction::RetryProfile,
            "explicit_overload",
        ),
    ];

    for (status, value, class, precommit_action, rule) in cases {
        let body = json_body(value);
        for (phase, action) in [
            (RuntimeHttpErrorPhase::PreCommit, precommit_action),
            (
                RuntimeHttpErrorPhase::Committed,
                RuntimeHttpErrorAction::PassThrough,
            ),
        ] {
            let policy = runtime_http_error_policy(status, &body, phase);
            assert_eq!(policy.class, class, "{status} {phase:?}");
            assert_eq!(policy.action, action, "{status} {phase:?}");
            assert_eq!(policy.rule, Some(rule), "{status} {phase:?}");
            assert_eq!(policy.message.as_deref(), Some("multiple signals"));
        }
    }

    let stream = json_body(serde_json::json!({
        "error": {
            "code": "rate_limit_exceeded",
            "type": "insufficient_quota",
            "message": "multiple signals"
        }
    }));
    for (phase, action) in [
        (
            RuntimeHttpErrorPhase::PreCommit,
            RuntimeHttpErrorAction::RotateProfile,
        ),
        (
            RuntimeHttpErrorPhase::Committed,
            RuntimeHttpErrorAction::PassThrough,
        ),
    ] {
        let policy = runtime_stream_error_policy(&stream, phase);
        assert_eq!(policy.class, RuntimeHttpErrorClass::Quota, "{phase:?}");
        assert_eq!(policy.action, action, "{phase:?}");
        assert_eq!(policy.rule, Some("explicit_quota"), "{phase:?}");
        assert_eq!(policy.message.as_deref(), Some("multiple signals"));
    }
}

#[test]
fn usage_limit_message_429_retries_precommit_when_not_authoritatively_classified() {
    let body = br#"{"error":{"message":"The usage limit has been reached"}}"#;

    for status in [402, 403] {
        let precommit = runtime_http_error_policy(status, body, RuntimeHttpErrorPhase::PreCommit);
        assert_eq!(precommit.class, RuntimeHttpErrorClass::Quota, "{status}");
        assert_eq!(
            precommit.action,
            RuntimeHttpErrorAction::RotateProfile,
            "{status}"
        );
        assert_eq!(precommit.rule, Some("explicit_quota"), "{status}");
        assert_eq!(
            precommit.message.as_deref(),
            Some("The usage limit has been reached"),
            "{status}"
        );

        let committed = runtime_http_error_policy(status, body, RuntimeHttpErrorPhase::Committed);
        assert_eq!(committed.class, RuntimeHttpErrorClass::Quota, "{status}");
        assert_eq!(
            committed.action,
            RuntimeHttpErrorAction::PassThrough,
            "{status}"
        );
        assert_eq!(committed.rule, Some("explicit_quota"), "{status}");
        assert_eq!(
            committed.message.as_deref(),
            Some("The usage limit has been reached"),
            "{status}"
        );
    }

    for phase in [
        RuntimeHttpErrorPhase::PreCommit,
        RuntimeHttpErrorPhase::Committed,
    ] {
        let policy = runtime_http_error_policy(429, body, phase);
        assert_eq!(
            policy.class,
            RuntimeHttpErrorClass::RateLimited,
            "{phase:?}"
        );
        assert_eq!(
            policy.action,
            if phase == RuntimeHttpErrorPhase::PreCommit {
                RuntimeHttpErrorAction::RetryProfile
            } else {
                RuntimeHttpErrorAction::PassThrough
            },
            "{phase:?}"
        );
        assert_eq!(policy.rule, Some("rate_limited"), "{phase:?}");
    }
}

#[test]
fn explicit_quota_codes_rotate_only_before_commit() {
    for code in [
        "insufficient_quota",
        "credit_balance_exhausted",
        "api_key_spend_limit_exceeded",
        "organization_spend_limit_exceeded",
        "project_spend_limit_exceeded",
        "usage_not_included",
    ] {
        let body = json_body(serde_json::json!({
            "error": {
                "code": code,
                "message": "Quota exhausted"
            }
        }));

        let precommit = runtime_http_error_policy(429, &body, RuntimeHttpErrorPhase::PreCommit);
        assert_eq!(precommit.class, RuntimeHttpErrorClass::Quota, "{code}");
        assert_eq!(
            precommit.action,
            RuntimeHttpErrorAction::RotateProfile,
            "{code}"
        );
        assert_eq!(precommit.rule, Some("explicit_quota"), "{code}");
        assert_eq!(precommit.message.as_deref(), Some("Quota exhausted"));

        let committed = runtime_http_error_policy(429, &body, RuntimeHttpErrorPhase::Committed);
        assert_eq!(committed.class, RuntimeHttpErrorClass::Quota, "{code}");
        assert_eq!(
            committed.action,
            RuntimeHttpErrorAction::PassThrough,
            "{code}"
        );
    }
}

#[test]
fn structured_sse_429_code_and_message_only_retry_before_commit() {
    let structured = br#"event: response.failed
data: {"type":"response.failed","response":{"error":{"code":"rate_limit_exceeded","message":"Rate limit exceeded"}}}

"#;
    let precommit = runtime_http_error_policy(429, structured, RuntimeHttpErrorPhase::PreCommit);
    assert_eq!(precommit.class, RuntimeHttpErrorClass::RateLimited);
    assert_eq!(precommit.action, RuntimeHttpErrorAction::RetryProfile);
    assert_eq!(precommit.message.as_deref(), Some("Rate limit exceeded"));

    let message_only = br#"event: response.failed
data: {"type":"response.failed","response":{"error":{"message":"The usage limit has been reached"}}}

"#;
    let passthrough =
        runtime_http_error_policy(429, message_only, RuntimeHttpErrorPhase::PreCommit);
    assert_eq!(passthrough.class, RuntimeHttpErrorClass::RateLimited);
    assert_eq!(passthrough.action, RuntimeHttpErrorAction::RetryProfile);
}

#[test]
fn rate_limit_policy_preserves_retry_after_from_body_and_header() {
    let body =
        br#"{"error":{"code":"rate_limit_exceeded","message":"Please try again in 11.054s."}}"#;
    let policy = runtime_http_error_policy(429, body, RuntimeHttpErrorPhase::PreCommit);

    assert_eq!(policy.class, RuntimeHttpErrorClass::RateLimited);
    assert_eq!(policy.action, RuntimeHttpErrorAction::RetryProfile);
    assert_eq!(policy.retry_after, Some(Duration::from_millis(11_054)));
    assert_eq!(
        runtime_retry_after_from_headers([("Retry-After", b"301".as_slice())]),
        Some(Duration::from_secs(300))
    );
}

#[test]
fn runtime_sse_rate_limit_is_not_classified_as_overload() {
    let event = crate::parse_runtime_sse_event(&[
        r#"{"type":"response.failed","response":{"error":{"code":"rate_limit_exceeded","message":"Please try again in 1s."}}}"#.to_string(),
    ]);

    assert!(!event.quota_blocked);
    assert!(event.rate_limited);
    assert!(!event.overloaded);
    assert_eq!(event.retry_after, Some(Duration::from_secs(1)));
}

#[test]
fn retry_after_parser_rejects_untrusted_or_zero_values() {
    for message in [
        "Please try again later.",
        "Please try again in 0s.",
        "Please try again in 1 minute.",
        "Please try again in NaNs.",
    ] {
        assert_eq!(runtime_retry_after_from_message(message), None, "{message}");
    }
    assert_eq!(
        runtime_retry_after_from_headers([("Retry-After", b"0".as_slice())]),
        None
    );
}

#[test]
fn canonical_codex_usage_limit_message_rotates_on_code_free_429() {
    let body = br#"{"error":{"message":"You've hit your usage limit. Upgrade to Pro or try again later."},"status":429}"#;
    let policy = runtime_http_error_policy(429, body, RuntimeHttpErrorPhase::PreCommit);

    assert_eq!(policy.class, RuntimeHttpErrorClass::Quota);
    assert_eq!(policy.action, RuntimeHttpErrorAction::RotateProfile);
    assert_eq!(policy.rule, Some("explicit_quota"));
}

#[test]
fn streaming_retry_requires_a_structured_explicit_code() {
    for body in [
        b"rate_limit_exceeded".as_slice(),
        b"server is overloaded".as_slice(),
        br#"{"error":{"message":"rate_limit_exceeded"}}"#,
        br#"{"error":{"code":"rate_limit_exceeded"}"#,
        br#"{"error":{"reason":"server is overloaded; try again"}}"#,
    ] {
        let policy = runtime_stream_error_policy(body, RuntimeHttpErrorPhase::PreCommit);
        assert_eq!(policy.class, RuntimeHttpErrorClass::Other);
        assert_eq!(policy.action, RuntimeHttpErrorAction::PassThrough);
    }

    for (code, expected_class, expected_action) in [
        (
            "rate_limit_exceeded",
            RuntimeHttpErrorClass::RateLimited,
            RuntimeHttpErrorAction::RetryProfile,
        ),
        (
            "slow_down",
            RuntimeHttpErrorClass::RateLimited,
            RuntimeHttpErrorAction::RetryProfile,
        ),
        (
            "server_is_overloaded",
            RuntimeHttpErrorClass::Overload,
            RuntimeHttpErrorAction::RetryProfile,
        ),
    ] {
        let body = json_body(serde_json::json!({
            "error": { "code": code, "message": "retryable provider failure" }
        }));
        let policy = runtime_stream_error_policy(&body, RuntimeHttpErrorPhase::PreCommit);
        assert_eq!(policy.class, expected_class, "{code}");
        assert_eq!(policy.action, expected_action, "{code}");
    }
}

#[test]
fn explicit_quota_code_matrix_rotates_only_before_commit() {
    let cases = [
        (
            "code_insufficient_quota",
            json_body(serde_json::json!({
                "error": {
                    "code": "insufficient_quota",
                    "message": "Quota exhausted"
                }
            })),
            "Quota exhausted",
        ),
        (
            "nested_usage_limit_code",
            json_body(serde_json::json!({
                "outer": [
                    {
                        "error": {
                            "code": "usage_limit_reached",
                            "message": "Usage limit reached"
                        }
                    }
                ]
            })),
            "Usage limit reached",
        ),
        (
            "nested_usage_not_included_type",
            json_body(serde_json::json!({
                "outer": [
                    {
                        "error": {
                            "type": "usage_not_included",
                            "message": "Workspace credits exhausted"
                        }
                    }
                ]
            })),
            "Workspace credits exhausted",
        ),
    ];

    for status in [403, 429] {
        for (label, body, message) in &cases {
            let precommit =
                runtime_http_error_policy(status, body, RuntimeHttpErrorPhase::PreCommit);
            assert_eq!(
                precommit.class,
                RuntimeHttpErrorClass::Quota,
                "{label} {status}"
            );
            assert_eq!(
                precommit.action,
                RuntimeHttpErrorAction::RotateProfile,
                "{label} {status}"
            );
            assert_eq!(precommit.rule, Some("explicit_quota"), "{label} {status}");
            assert_eq!(
                precommit.message.as_deref(),
                Some(*message),
                "{label} {status}"
            );

            let committed =
                runtime_http_error_policy(status, body, RuntimeHttpErrorPhase::Committed);
            assert_eq!(
                committed.class,
                RuntimeHttpErrorClass::Quota,
                "{label} {status}"
            );
            assert_eq!(
                committed.action,
                RuntimeHttpErrorAction::PassThrough,
                "{label} {status}"
            );
            assert_eq!(committed.rule, Some("explicit_quota"), "{label} {status}");
        }
    }
}

#[test]
fn transient_5xx_retries_only_before_commit() {
    for status in [500, 502, 503, 504, 529] {
        let precommit = runtime_http_error_policy(
            status,
            b"backend unavailable",
            RuntimeHttpErrorPhase::PreCommit,
        );
        assert_eq!(
            precommit.class,
            RuntimeHttpErrorClass::TransientServer,
            "{status}"
        );
        assert_eq!(
            precommit.action,
            RuntimeHttpErrorAction::RetryProfile,
            "{status}"
        );
        assert_eq!(precommit.rule, Some("transient_5xx"), "{status}");

        let committed = runtime_http_error_policy(
            status,
            b"backend unavailable",
            RuntimeHttpErrorPhase::Committed,
        );
        assert_eq!(
            committed.action,
            RuntimeHttpErrorAction::PassThrough,
            "{status}"
        );
    }
}

#[test]
fn failure_policy_is_transport_parity_safe_before_and_after_commit() {
    #[derive(Clone, Copy, Debug)]
    enum Surface {
        ResponsesHttp,
        ResponsesSse,
        Compact,
        Noncompact,
        WebsocketHandshake,
        WebsocketMessage,
    }

    let surfaces = [
        Surface::ResponsesHttp,
        Surface::ResponsesSse,
        Surface::Compact,
        Surface::Noncompact,
        Surface::WebsocketHandshake,
        Surface::WebsocketMessage,
    ];
    let cases: [(&str, u16, &[u8], RuntimeHttpErrorClass, RuntimeHttpErrorAction); 8] = [
        (
            "generic_429",
            429,
            br#"{"error":{"message":"Too Many Requests"}}"#,
            RuntimeHttpErrorClass::RateLimited,
            RuntimeHttpErrorAction::RetryProfile,
        ),
        (
            "explicit_quota",
            429,
            br#"{"error":{"code":"insufficient_quota","message":"Quota exhausted"}}"#,
            RuntimeHttpErrorClass::Quota,
            RuntimeHttpErrorAction::RotateProfile,
        ),
        (
            "api_key_spend_limit",
            429,
            br#"{"error":{"code":"api_key_spend_limit_exceeded","message":"API key spend limit exceeded"}}"#,
            RuntimeHttpErrorClass::Quota,
            RuntimeHttpErrorAction::RotateProfile,
        ),
        (
            "project_spend_limit",
            429,
            br#"{"error":{"code":"project_spend_limit_exceeded","message":"Project spend limit exceeded"}}"#,
            RuntimeHttpErrorClass::Quota,
            RuntimeHttpErrorAction::RotateProfile,
        ),
        (
            "organization_spend_limit",
            429,
            br#"{"error":{"code":"organization_spend_limit_exceeded","message":"Organization spend limit exceeded"}}"#,
            RuntimeHttpErrorClass::Quota,
            RuntimeHttpErrorAction::RotateProfile,
        ),
        (
            "workspace_credits",
            429,
            br#"{"error":{"code":"workspace_member_credits_depleted","message":"Workspace credits exhausted"}}"#,
            RuntimeHttpErrorClass::Quota,
            RuntimeHttpErrorAction::RotateProfile,
        ),
        (
            "overload",
            503,
            br#"{"error":{"code":"server_is_overloaded","message":"Server is overloaded"}}"#,
            RuntimeHttpErrorClass::Overload,
            RuntimeHttpErrorAction::RetryProfile,
        ),
        (
            "auth",
            401,
            br#"{"error":{"code":"unauthorized","message":"Unauthorized"}}"#,
            RuntimeHttpErrorClass::Other,
            RuntimeHttpErrorAction::PassThrough,
        ),
    ];

    for surface in surfaces {
        for (label, status, body, expected_class, expected_precommit_action) in cases {
            let classify = |phase| match surface {
                Surface::ResponsesSse | Surface::WebsocketMessage => {
                    runtime_stream_error_policy(body, phase)
                }
                Surface::ResponsesHttp
                | Surface::Compact
                | Surface::Noncompact
                | Surface::WebsocketHandshake => runtime_http_error_policy(status, body, phase),
            };

            let statusless_stream_generic = label == "generic_429"
                && matches!(surface, Surface::ResponsesSse | Surface::WebsocketMessage);
            let expected_surface_class = if statusless_stream_generic {
                RuntimeHttpErrorClass::Other
            } else {
                expected_class
            };
            let expected_surface_action = if statusless_stream_generic {
                RuntimeHttpErrorAction::PassThrough
            } else {
                expected_precommit_action
            };
            let precommit = classify(RuntimeHttpErrorPhase::PreCommit);
            assert_eq!(
                precommit.class, expected_surface_class,
                "{surface:?} {label} precommit class"
            );
            assert_eq!(
                precommit.action, expected_surface_action,
                "{surface:?} {label} precommit action"
            );

            let committed = classify(RuntimeHttpErrorPhase::Committed);
            assert_eq!(
                committed.class, expected_surface_class,
                "{surface:?} {label} committed class"
            );
            assert_eq!(
                committed.action,
                RuntimeHttpErrorAction::PassThrough,
                "{surface:?} {label} committed action"
            );
        }
    }
}

#[test]
fn kernel_observability_labels_preserve_http_error_contracts() {
    assert_eq!(
        runtime_http_error_class_label(RuntimeHttpErrorClass::Quota),
        "quota"
    );
    assert_eq!(
        runtime_http_error_class_label(RuntimeHttpErrorClass::RateLimited),
        "rate_limited"
    );
    assert_eq!(
        runtime_http_error_class_label(RuntimeHttpErrorClass::ProfileUnavailable),
        "profile_unavailable"
    );
    assert_eq!(
        runtime_http_error_class_label(RuntimeHttpErrorClass::Overload),
        "overload"
    );
    assert_eq!(
        runtime_http_error_class_label(RuntimeHttpErrorClass::TransientServer),
        "transient_5xx"
    );
    assert_eq!(
        runtime_http_error_class_label(RuntimeHttpErrorClass::Other),
        "other"
    );
    assert_eq!(
        runtime_http_error_action_label(RuntimeHttpErrorAction::PassThrough),
        "pass_through"
    );
    assert_eq!(
        runtime_http_error_action_label(RuntimeHttpErrorAction::RotateProfile),
        "rotate_profile"
    );
    assert_eq!(
        runtime_http_error_action_label(RuntimeHttpErrorAction::RetryProfile),
        "retry_profile"
    );
}

#[path = "error_policy/retry_headers.rs"]
mod retry_headers;
