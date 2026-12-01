use super::*;

const SESSION: &str = "019c9e3d-45a0-7ad0-a6ee-b194ac2d44f9";

#[test]
fn overlong_codex_error_tag_does_not_trigger_recovery() {
    let rollout = serde_json::json!({
        "type": "event_msg",
        "payload": {"type": "error", "codex_error_info": "x".repeat(257)}
    });
    assert_eq!(runtime_workflow_recovery_class(&rollout, SESSION), None);
}

#[test]
fn structured_rollout_and_app_server_errors_are_recoverable() {
    for (info, class) in [
        (
            "usage_limit_exceeded",
            RuntimeWorkflowRecoveryClass::UsageLimit,
        ),
        (
            "rate_limit_exceeded",
            RuntimeWorkflowRecoveryClass::RateLimit,
        ),
        ("server_overloaded", RuntimeWorkflowRecoveryClass::Overload),
        ("unauthorized", RuntimeWorkflowRecoveryClass::Auth),
    ] {
        let rollout = serde_json::json!({
            "type": "event_msg",
            "payload": {"type": "error", "codex_error_info": info}
        });
        assert_eq!(
            runtime_workflow_recovery_class(&rollout, SESSION),
            Some(class)
        );
    }
    let notification = serde_json::json!({
        "method": "turn/completed",
        "params": {
            "threadId": SESSION,
            "turn": {
                "status": "failed",
                "error": {
                    "codexErrorInfo": {
                        "responseTooManyFailedAttempts": {"httpStatusCode": 503}
                    }
                }
            }
        }
    });
    assert_eq!(
        runtime_workflow_recovery_class(&notification, SESSION),
        Some(RuntimeWorkflowRecoveryClass::Transport)
    );
}

#[test]
fn global_or_ambiguous_failures_do_not_trigger_recovery() {
    for info in [
        serde_json::json!("badRequest"),
        serde_json::json!("cyberPolicy"),
        serde_json::json!("misalignmentPolicyViolation"),
        serde_json::json!("sandboxError"),
        serde_json::json!("contextWindowExceeded"),
        serde_json::json!("sessionBudgetExceeded"),
        serde_json::json!("activeTurnNotSteerable"),
        serde_json::json!("other"),
        serde_json::json!({"responseTooManyFailedAttempts": {"httpStatusCode": 400}}),
    ] {
        let value = serde_json::json!({
            "type": "event_msg",
            "payload": {"type": "error", "codexErrorInfo": info}
        });
        assert_eq!(runtime_workflow_recovery_class(&value, SESSION), None);
    }
    let cancelled = serde_json::json!({
        "method": "turn/completed",
        "params": {
            "threadId": SESSION,
            "turn": {
                "status": "cancelled",
                "error": {"codexErrorInfo": "usageLimitExceeded"}
            }
        }
    });
    assert_eq!(runtime_workflow_recovery_class(&cancelled, SESSION), None);
    let wrong_session = serde_json::json!({
        "method": "turn/completed",
        "params": {
            "threadId": "019c9e3d-45a0-7ad0-a6ee-b194ac2d4400",
            "turn": {
                "status": "failed",
                "error": {"codexErrorInfo": "usageLimitExceeded"}
            }
        }
    });
    assert_eq!(
        runtime_workflow_recovery_class(&wrong_session, SESSION),
        None
    );
    let intermediate_stream_error = serde_json::json!({
        "type": "stream_error",
        "codexErrorInfo": {"responseStreamDisconnected": {"httpStatusCode": 503}}
    });
    assert_eq!(
        runtime_workflow_recovery_class(&intermediate_stream_error, SESSION),
        None
    );
}

#[test]
fn official_unexpected_status_display_is_classified_narrowly() {
    for (message, class) in [
        (
            "unexpected status 403 Forbidden: You've hit your usage limit. Upgrade to Pro (https://chatgpt.com/explore/pro), url: https://example.com/backend-api/codex/responses",
            RuntimeWorkflowRecoveryClass::UsageLimit,
        ),
        (
            "unexpected status 503 Service Unavailable: service unavailable, url: https://example.com/backend-api/codex/responses",
            RuntimeWorkflowRecoveryClass::Transport,
        ),
        (
            "unexpected status 401 Unauthorized: Unauthorized",
            RuntimeWorkflowRecoveryClass::Auth,
        ),
        (
            "unexpected status 403 Forbidden: {\"detail\":{\"code\":\"deactivated_workspace\",\"message\":\"workspace unavailable\"}}, url: https://example.com/backend-api/codex/responses",
            RuntimeWorkflowRecoveryClass::ProfileUnavailable,
        ),
    ] {
        let value = serde_json::json!({
            "type": "event_msg",
            "payload": {
                "type": "error",
                "message": message,
                "codex_error_info": "other"
            }
        });
        assert_eq!(
            runtime_workflow_recovery_class(&value, SESSION),
            Some(class)
        );
    }

    for message in [
        "unexpected status 403 Forbidden: content policy rejected this request",
        "unexpected status 400 Bad Request: invalid argument",
        "the docs say unexpected status 503 Service Unavailable",
    ] {
        let value = serde_json::json!({
            "type": "event_msg",
            "payload": {
                "type": "error",
                "message": message,
                "codex_error_info": "other"
            }
        });
        assert_eq!(runtime_workflow_recovery_class(&value, SESSION), None);
    }
}

#[test]
fn effective_model_tracks_turn_context_and_official_reroutes() {
    for (value, expected) in [
        (
            serde_json::json!({
                "type": "turn_context",
                "payload": {"model": "gpt-5.6-luna"}
            }),
            "gpt-5.6-luna",
        ),
        (
            serde_json::json!({
                "type": "event_msg",
                "payload": {
                    "type": "model_reroute",
                    "from_model": "gpt-5.3-codex",
                    "to_model": "gpt-5.2",
                    "reason": "high_risk_cyber_activity"
                }
            }),
            "gpt-5.2",
        ),
        (
            serde_json::json!({
                "method": "model/rerouted",
                "params": {"toModel": "gpt-5.2"}
            }),
            "gpt-5.2",
        ),
    ] {
        assert_eq!(
            runtime_workflow_effective_model(&value).as_deref(),
            Some(expected)
        );
    }
    assert_eq!(
        runtime_workflow_effective_model(&serde_json::json!({
            "type": "turn_context",
            "payload": {"model": "bad\nmodel"}
        })),
        None
    );
}

#[test]
fn workflow_evidence_resets_per_user_turn_and_never_infers_non_acceptance() {
    let mut evidence = RuntimeWorkflowEvidence::default();
    observe_runtime_workflow_evidence(
        &serde_json::json!({
            "type": "response_item",
            "payload": {"type": "message", "role": "user"}
        }),
        &mut evidence,
    );
    assert_eq!(evidence.acceptance_state, "accepted_but_uncommitted");
    observe_runtime_workflow_evidence(
        &serde_json::json!({
            "type": "event_msg",
            "payload": {"type": "agent_message"}
        }),
        &mut evidence,
    );
    assert_eq!(evidence.acceptance_state, "committed");
    observe_runtime_workflow_evidence(
        &serde_json::json!({
            "type": "response_item",
            "payload": {"type": "function_call_output"}
        }),
        &mut evidence,
    );
    assert_eq!(evidence.acceptance_state, "side_effect_observed");
    assert_eq!(evidence.side_effect_state, "observed");

    observe_runtime_workflow_evidence(
        &serde_json::json!({
            "type": "event_msg",
            "payload": {"type": "turn_started", "turn_id": "turn-2"}
        }),
        &mut evidence,
    );
    assert_eq!(evidence, RuntimeWorkflowEvidence::default());

    observe_runtime_workflow_evidence(
        &serde_json::json!({
            "type": "event_msg",
            "payload": {"type": "user_message"}
        }),
        &mut evidence,
    );
    assert_eq!(evidence.acceptance_state, "accepted_but_uncommitted");
    assert_eq!(evidence.stream_committed, Some(false));
    assert_eq!(evidence.side_effect_state, "none");
}

#[test]
fn native_task_complete_error_is_classified_from_real_rollout_shape() {
    // The native Codex rollout persists terminal failures without a turn.status.
    // Do not replace this fixture with the different app-server notification.
    for (info, expected) in [
        (
            "server_overloaded",
            Some(RuntimeWorkflowRecoveryClass::Overload),
        ),
        (
            "usage_limit_exceeded",
            Some(RuntimeWorkflowRecoveryClass::UsageLimit),
        ),
        (
            "rate_limit_exceeded",
            Some(RuntimeWorkflowRecoveryClass::RateLimit),
        ),
        ("context_window_exceeded", None),
    ] {
        let payload = serde_json::json!({
            "type": "task_complete",
            "root_turn_id": "turn-fixture",
            "turn_id": "turn-fixture",
            "last_agent_message": null,
            "error": {
                "message": "synthetic terminal failure",
                "codex_error_info": info
            },
            "started_at": 1767225600,
            "completed_at": 1767225601,
            "duration_ms": 1000,
            "time_to_first_token_ms": 10
        });
        let mut alias = payload.clone();
        alias["type"] = serde_json::json!("turn_complete");
        for record in [
            serde_json::json!({"type":"event_msg", "payload":payload}),
            payload,
            serde_json::json!({"type":"event_msg", "payload":alias}),
            alias,
        ] {
            assert_eq!(
                runtime_workflow_recovery_class(&record, SESSION),
                expected,
                "native task completion: {record}"
            );
        }
    }
}

#[test]
fn native_task_complete_rejects_success_cancelled_foreign_and_quoted_errors() {
    let failure =
        serde_json::json!({"message":"synthetic overload", "codex_error_info":"server_overloaded"});
    for record in [
        serde_json::json!({"type":"event_msg","payload":{"type":"task_complete","error":null}}),
        serde_json::json!({"type":"event_msg","payload":{"type":"task_complete","error":failure,"status":"cancelled"}}),
        serde_json::json!({"type":"event_msg","payload":{"type":"task_complete","error":failure,"status":"completed"}}),
        serde_json::json!({"type":"event_msg","payload":{"type":"task_complete","error":failure,"thread_id":"other-thread"}}),
        serde_json::json!({"type":"response_item","payload":{"type":"message","role":"user","content":failure}}),
        serde_json::json!({"type":"event_msg","payload":{"type":"task_complete","error":"server_overloaded"}}),
        serde_json::json!({"type":"event_msg","payload":{"type":"task_complete","error":{"message":"Selected model is at capacity. Please try a different model."}}}),
        serde_json::json!({"method":"turn/completed","params":{"threadId":SESSION,"turn":{"status":"completed","error":failure}}}),
        serde_json::json!({"type":"event_msg","payload":{"type":"stream_error","error":failure}}),
    ] {
        assert_eq!(
            runtime_workflow_recovery_class(&record, SESSION),
            None,
            "{record}"
        );
    }
}

#[test]
fn native_task_started_resets_previous_turn_acceptance_evidence() {
    for tag in ["task_started", "turn_started"] {
        let start = serde_json::json!({"type":tag,"turn_id":"next-turn"});
        for event in [
            serde_json::json!({"type":"event_msg","payload":start}),
            start,
        ] {
            let mut evidence = RuntimeWorkflowEvidence {
                acceptance_state: "side_effect_observed",
                stream_committed: Some(true),
                side_effect_state: "observed",
            };
            observe_runtime_workflow_evidence(&event, &mut evidence);
            assert_eq!(
                evidence,
                RuntimeWorkflowEvidence::default(),
                "a new native turn must not reuse the previous turn's acceptance: {event}"
            );
        }
    }
}

#[test]
fn native_request_timeout_has_a_recoverable_transport_class() {
    for message in [
        "request timed out",
        "Error running remote compact task: request timed out",
    ] {
        let record = serde_json::json!({
            "type":"event_msg", "payload":{
                "type":"task_complete", "turn_id":"synthetic-timeout-turn",
                "error":{"message":message, "codex_error_info":"other"}
            }
        });
        assert_eq!(
            runtime_workflow_recovery_class(&record, SESSION),
            Some(RuntimeWorkflowRecoveryClass::Transport),
            "native timeout must not strand a completed failed turn: {message}"
        );
    }
}

#[test]
fn timeout_text_does_not_override_explicit_failure_or_terminal_guards() {
    for (info, status, message) in [
        ("other", Some(400_u16), "request timed out"),
        ("other", Some(401), "request timed out"),
        ("other", Some(429), "request timed out"),
        ("contextWindowExceeded", None, "request timed out"),
        ("other", None, "a tool reported request timed out"),
        ("other", None, "request timed out; rerun all tools"),
    ] {
        let record = serde_json::json!({"type":"event_msg","payload":{
            "type":"task_complete", "error":{
                "message":message, "codex_error_info":info, "http_status_code":status
            }
        }});
        assert_eq!(
            runtime_workflow_recovery_class(&record, SESSION),
            None,
            "{record}"
        );
    }
    for status in ["completed", "cancelled", "interrupted"] {
        let record = serde_json::json!({"type":"task_complete","status":status,
            "error":{"message":"request timed out","codex_error_info":"other"}});
        assert_eq!(runtime_workflow_recovery_class(&record, SESSION), None);
    }
    let foreign = serde_json::json!({"type":"task_complete","session_id":"other-session",
        "error":{"message":"request timed out","codex_error_info":"other"}});
    assert_eq!(runtime_workflow_recovery_class(&foreign, SESSION), None);
}

#[test]
fn workflow_progress_projection_preserves_control_and_compaction_boundaries() {
    let mut evidence = RuntimeWorkflowEvidence::default();
    for value in [
        serde_json::json!(null),
        serde_json::json!({"type":"event_msg", "payload":{"type":"task_started"}}),
        serde_json::json!({"type":"event_msg", "payload":{"type":"thread_goal_updated"}}),
        serde_json::json!({"type":"response_item", "payload":{"type":"message", "role":"user"}}),
    ] {
        assert!(!observe_runtime_workflow_evidence(&value, &mut evidence));
    }
    let output = serde_json::json!({"type":"response_item", "payload":{"type":"message", "role":"assistant"}});
    assert!(observe_runtime_workflow_evidence(&output, &mut evidence));
    assert!(
        !observe_runtime_workflow_evidence(&output, &mut evidence),
        "another record in the same committed turn is not a new commitment"
    );
    for value in [
        serde_json::json!({"type":"compacted", "payload":{}}),
        serde_json::json!({"type":"event_msg", "payload":{"type":"context_compacted"}}),
    ] {
        assert!(observe_runtime_workflow_evidence(&value, &mut evidence));
    }
    assert!(
        !observe_runtime_workflow_evidence(
            &serde_json::json!({"type":"response_item", "payload":{"type":"context_compacted"}}),
            &mut evidence,
        ),
        "a matching payload under an unrelated envelope is not completed compaction"
    );
}
