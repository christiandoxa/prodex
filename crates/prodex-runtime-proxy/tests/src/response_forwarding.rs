use super::*;

#[test]
fn skips_runtime_response_headers_case_insensitively() {
    assert!(should_skip_runtime_response_header("Connection"));
    assert!(should_skip_runtime_response_header("content-length"));
    assert!(should_skip_runtime_response_header("Keep-Alive"));
    assert!(should_skip_runtime_response_header("Proxy-Authenticate"));
    assert!(should_skip_runtime_response_header("Proxy-Authorization"));
    assert!(should_skip_runtime_response_header("TE"));
    assert!(should_skip_runtime_response_header("Trailer"));
    assert!(should_skip_runtime_response_header("TRANSFER-ENCODING"));
    assert!(should_skip_runtime_response_header("Upgrade"));
    assert!(!should_skip_runtime_response_header("Date"));
    assert!(!should_skip_runtime_response_header("Server"));
    assert!(!should_skip_runtime_response_header("content-encoding"));
    assert!(!should_skip_runtime_response_header("x-codex-turn-state"));
    assert!(!should_skip_runtime_response_header("content-type"));
}

#[test]
fn filters_text_response_headers_without_rewriting_values() {
    let headers = runtime_forward_text_response_headers([
        ("Content-Type", "text/event-stream"),
        ("Content-Encoding", "gzip"),
        ("Date", "today"),
        ("Server", "upstream"),
        ("x-codex-turn-state", " ts-1 "),
    ]);

    assert_eq!(
        headers,
        vec![
            ("Content-Type".to_string(), "text/event-stream".to_string()),
            ("Content-Encoding".to_string(), "gzip".to_string()),
            ("Date".to_string(), "today".to_string()),
            ("Server".to_string(), "upstream".to_string()),
            ("x-codex-turn-state".to_string(), " ts-1 ".to_string()),
        ]
    );
}

#[test]
fn filters_connection_named_text_response_headers() {
    let headers = runtime_forward_text_response_headers([
        ("Connection", "keep-alive, X-Local-Hop"),
        ("X-Local-Hop", "strip-me"),
        ("x-codex-turn-state", "keep-me"),
    ]);

    assert_eq!(
        headers,
        vec![("x-codex-turn-state".to_string(), "keep-me".to_string())]
    );
}

#[test]
fn filters_connection_tokens_case_insensitively_and_keeps_unrelated_headers() {
    let headers = runtime_forward_text_response_headers([
        ("Connection", " keep-alive, X-LOCAL-HOP , x-second "),
        ("X-Local-Hop", "strip-me"),
        ("x-second", "strip-too"),
        ("x-keep", "keep-me"),
    ]);

    assert_eq!(headers, vec![("x-keep".to_string(), "keep-me".to_string())]);
}

#[test]
fn preserves_codex_0145_backend_response_headers() {
    let headers = runtime_forward_text_response_headers([
        ("x-request-id", "req-0142"),
        ("openai-model", "gpt-5"),
        ("x-models-etag", "models-etag-0142"),
        ("x-reasoning-included", "true"),
        ("x-codex-primary-used-percent", "12.5"),
        ("x-codex-primary-window-minutes", "60"),
        ("x-codex-credits-has-credits", "true"),
        ("x-codex-credits-unlimited", "false"),
        ("x-codex-credits-balance", ""),
        (
            "x-codex-rate-limit-reached-type",
            "workspace_member_usage_limit_reached",
        ),
        ("x-codex-turn-state", "turn-state-0142"),
        ("x-codex-safety-buffering-enabled", "true"),
        ("x-codex-safety-buffering-faster-model", "gpt-5-mini"),
        ("Content-Length", "999"),
    ]);

    assert_eq!(
        headers,
        vec![
            ("x-request-id".to_string(), "req-0142".to_string()),
            ("openai-model".to_string(), "gpt-5".to_string()),
            ("x-models-etag".to_string(), "models-etag-0142".to_string()),
            ("x-reasoning-included".to_string(), "true".to_string()),
            (
                "x-codex-primary-used-percent".to_string(),
                "12.5".to_string()
            ),
            (
                "x-codex-primary-window-minutes".to_string(),
                "60".to_string()
            ),
            (
                "x-codex-credits-has-credits".to_string(),
                "true".to_string()
            ),
            ("x-codex-credits-unlimited".to_string(), "false".to_string()),
            ("x-codex-credits-balance".to_string(), "".to_string()),
            (
                "x-codex-rate-limit-reached-type".to_string(),
                "workspace_member_usage_limit_reached".to_string()
            ),
            (
                "x-codex-turn-state".to_string(),
                "turn-state-0142".to_string()
            ),
            (
                "x-codex-safety-buffering-enabled".to_string(),
                "true".to_string()
            ),
            (
                "x-codex-safety-buffering-faster-model".to_string(),
                "gpt-5-mini".to_string()
            ),
        ]
    );
}

#[test]
fn filters_binary_response_headers_without_utf8_requirement() {
    let headers = runtime_forward_binary_response_headers([
        ("Date", b"today".as_slice()),
        ("Server", b"upstream".as_slice()),
        ("x-binary", b"\xff\x00".as_slice()),
    ]);

    assert_eq!(
        headers,
        vec![
            ("Date".to_string(), b"today".to_vec()),
            ("Server".to_string(), b"upstream".to_vec()),
            ("x-binary".to_string(), b"\xff\x00".to_vec()),
        ]
    );
}

#[path = "response_forwarding_connection_batch.rs"]
mod connection_batch_tests;

#[test]
fn filters_connection_named_binary_response_headers() {
    let headers = runtime_forward_binary_response_headers([
        ("Connection", b"X-Local-Hop".as_slice()),
        ("X-Local-Hop", b"strip-me".as_slice()),
        ("x-binary", b"\xff\x00".as_slice()),
    ]);

    assert_eq!(
        headers,
        vec![("x-binary".to_string(), b"\xff\x00".to_vec())]
    );
}

#[test]
fn binary_connection_values_ignore_invalid_utf8_and_preserve_binary_headers() {
    let headers = runtime_forward_binary_response_headers([
        ("Connection", b"X-Local-Hop, \xff".as_slice()),
        ("X-Local-Hop", b"strip-me".as_slice()),
        ("x-binary", b"\xff\x00".as_slice()),
    ]);

    assert_eq!(
        headers,
        vec![
            ("X-Local-Hop".to_string(), b"strip-me".to_vec()),
            ("x-binary".to_string(), b"\xff\x00".to_vec()),
        ]
    );
}

#[test]
fn extracts_buffered_response_metadata_from_binary_headers() {
    let headers = [
        ("x-extra", b"ignored".as_slice()),
        ("content-type", b" application/json ".as_slice()),
    ];

    let metadata = runtime_buffered_response_metadata(201, headers, 42);

    assert_eq!(
        metadata,
        RuntimeBufferedResponseMetadata {
            status: 201,
            content_type: Some("application/json"),
            body_bytes: 42,
        }
    );
}

#[test]
fn content_type_selection_is_mojo_owned_and_rejects_invalid_utf8_values() {
    let headers = [
        ("Content-Type", b"\xfftext/event-stream".as_slice()),
        ("content-type", b" application/json ".as_slice()),
    ];

    assert_eq!(
        runtime_response_content_type_from_binary_headers(headers),
        Some("application/json")
    );
}

#[test]
fn classifies_sse_content_type_case_insensitively() {
    assert_eq!(
        runtime_response_forwarding_body_kind(Some("text/event-stream; charset=utf-8")),
        RuntimeResponseForwardingBodyKind::Sse
    );
    assert_eq!(
        runtime_response_forwarding_body_kind(Some("TEXT/EVENT-STREAM")),
        RuntimeResponseForwardingBodyKind::Sse
    );
    assert_eq!(
        runtime_response_forwarding_body_kind(None),
        RuntimeResponseForwardingBodyKind::Unary
    );
}

#[test]
fn extracts_response_header_values_case_insensitively_and_trims() {
    let value = runtime_response_header_value(
        [
            ("x-empty", "   "),
            ("X-Codex-Turn-State", " ts-1 "),
            ("x-codex-turn-state", "ts-2"),
        ],
        "x-codex-turn-state",
    );

    assert_eq!(value.as_deref(), Some("ts-1"));
    assert_eq!(
        runtime_response_header_value([("x-empty", "   ")], "x-empty"),
        None
    );
}

#[test]
fn detects_sse_stream_headers_for_chunk_flush_policy() {
    assert!(runtime_stream_response_should_flush_each_chunk([(
        "Content-Type",
        "TEXT/EVENT-STREAM; charset=utf-8"
    ),]));
    assert!(!runtime_stream_response_should_flush_each_chunk([(
        "Content-Type",
        "application/json"
    ),]));
}

#[test]
fn builds_sse_commit_detail_for_logs() {
    assert_eq!(
        runtime_sse_forwarding_commit_detail(17, 2),
        RuntimeSseForwardingCommitDetail {
            prelude_bytes: 17,
            response_id_count: 2,
        }
    );
}

#[test]
fn token_usage_logging_accepts_terminal_and_completed_events() {
    assert!(runtime_token_usage_event_is_loggable(None));
    assert!(runtime_token_usage_event_is_loggable(Some(
        "response.completed"
    )));
    assert!(runtime_token_usage_event_is_loggable(Some(
        "tool.completed"
    )));
    assert!(!runtime_token_usage_event_is_loggable(Some(
        "response.delta"
    )));
}

#[test]
fn live_token_usage_is_loggable_only_on_generation_events_with_output_tokens() {
    assert!(runtime_token_usage_event_is_live(
        Some("response.output_text.delta"),
        Some(RuntimeTokenUsage {
            output_tokens: 1,
            ..RuntimeTokenUsage::default()
        })
    ));
    assert!(!runtime_token_usage_event_is_live(
        Some("response.output_text.delta"),
        Some(RuntimeTokenUsage::default())
    ));
    assert!(!runtime_token_usage_event_is_live(
        Some("response.created"),
        Some(RuntimeTokenUsage {
            output_tokens: 1,
            ..RuntimeTokenUsage::default()
        })
    ));
}

#[test]
fn current_codex_generation_deltas_are_output_boundaries_only() {
    for event_type in [
        "response.output_item.added",
        "response.content_part.added",
        "response.reasoning_summary_part.added",
    ] {
        assert!(!runtime_response_event_is_generation_start(Some(
            event_type
        )));
    }
    for event_type in [
        "response.output_text.delta",
        "response.refusal.delta",
        "response.reasoning_summary_text.delta",
        "response.reasoning_text.delta",
        "response.function_call_arguments.delta",
        "response.mcp_call_arguments.delta",
        "response.custom_tool_call_input.delta",
    ] {
        assert!(runtime_token_usage_event_is_live(
            Some(event_type),
            Some(RuntimeTokenUsage {
                output_tokens: 1,
                ..RuntimeTokenUsage::default()
            })
        ));
    }
    for event_type in [
        "response.created",
        "response.in_progress",
        "response.output_text.done",
        "response.reasoning_summary_text.done",
        "response.output_item.done",
    ] {
        assert!(!runtime_response_event_is_generation_start(Some(
            event_type
        )));
    }
}

#[test]
fn current_codex_reasoning_first_fixture_times_final_usage() {
    let mut state = RuntimeSseTapState::default();
    let mut effects = Vec::new();
    for chunk in include_bytes!("../fixtures/codex-0.153.0-reasoning-first.sse").chunks(17) {
        effects.extend(state.observe_chunk(chunk));
    }
    effects.extend(state.finish_pending());

    let Some(RuntimeSseTapEffect::LogTokenUsageWithGeneration {
        usage: RuntimeTokenUsage { output_tokens, .. },
        generation_ms,
    }) = effects.iter().find(|effect| {
        matches!(
            effect,
            RuntimeSseTapEffect::LogTokenUsageWithGeneration { .. }
        )
    })
    else {
        panic!("current Codex reasoning-first completion should be timed");
    };
    assert_eq!(*output_tokens, 7);
    assert!(*generation_ms > 0);
}

#[test]
fn responses_precommit_attempt_plan_preserves_precedence_and_commit_boundary() {
    let plan = |status, class, action, retryable_previous, token_invalidated, committed| {
        runtime_responses_precommit_attempt_plan(
            status,
            class,
            action,
            retryable_previous,
            token_invalidated,
            committed,
        )
    };

    assert_eq!(
        plan(
            401,
            RuntimeHttpErrorClass::Other,
            RuntimeHttpErrorAction::PassThrough,
            false,
            false,
            false,
        ),
        RuntimeResponsesPrecommitAttemptPlan::AuthFailed
    );
    assert_eq!(
        plan(
            429,
            RuntimeHttpErrorClass::Quota,
            RuntimeHttpErrorAction::RotateProfile,
            false,
            false,
            false,
        ),
        RuntimeResponsesPrecommitAttemptPlan::QuotaBlocked
    );
    assert_eq!(
        plan(
            429,
            RuntimeHttpErrorClass::RateLimited,
            RuntimeHttpErrorAction::RetryProfile,
            false,
            false,
            false,
        ),
        RuntimeResponsesPrecommitAttemptPlan::RateLimited
    );
    assert_eq!(
        plan(
            503,
            RuntimeHttpErrorClass::TransientServer,
            RuntimeHttpErrorAction::RetryProfile,
            false,
            false,
            false,
        ),
        RuntimeResponsesPrecommitAttemptPlan::Overloaded
    );
    assert_eq!(
        plan(
            400,
            RuntimeHttpErrorClass::Other,
            RuntimeHttpErrorAction::PassThrough,
            true,
            true,
            false,
        ),
        RuntimeResponsesPrecommitAttemptPlan::PreviousResponseNotFound
    );
    assert_eq!(
        plan(
            403,
            RuntimeHttpErrorClass::Other,
            RuntimeHttpErrorAction::PassThrough,
            false,
            true,
            false,
        ),
        RuntimeResponsesPrecommitAttemptPlan::Success {
            note_auth_failure: true,
        }
    );
    assert_eq!(
        plan(
            429,
            RuntimeHttpErrorClass::Quota,
            RuntimeHttpErrorAction::RotateProfile,
            false,
            false,
            true,
        ),
        RuntimeResponsesPrecommitAttemptPlan::Success {
            note_auth_failure: false,
        }
    );
}

#[test]
fn responses_precommit_attempt_plan_rejects_invalid_abi_tags() {
    let result = unsafe {
        prodex_runtime_response_forwarding_classify_v1(
            super::RESPONSE_FORWARDING_PRECOMMIT_ATTEMPT,
            0,
            0,
            0,
            6_u64 << 16,
        )
    };
    assert_eq!(result, -1);
}

#[test]
fn standard_and_compact_attempt_plans_preserve_precedence_and_commit_boundary() {
    let plan = |status, class, action, previous, token, committed| {
        runtime_response_forwarding_attempt_plan(status, class, action, previous, token, committed)
    };

    assert_eq!(
        plan(
            401,
            RuntimeHttpErrorClass::Other,
            RuntimeHttpErrorAction::PassThrough,
            false,
            false,
            false,
        ),
        RuntimeResponseForwardingAttemptPlan::AuthFailed
    );
    assert_eq!(
        plan(
            429,
            RuntimeHttpErrorClass::Quota,
            RuntimeHttpErrorAction::RotateProfile,
            false,
            false,
            false,
        ),
        RuntimeResponseForwardingAttemptPlan::QuotaRetry
    );
    assert_eq!(
        plan(
            429,
            RuntimeHttpErrorClass::RateLimited,
            RuntimeHttpErrorAction::RetryProfile,
            false,
            false,
            false,
        ),
        RuntimeResponseForwardingAttemptPlan::RateLimited
    );
    assert_eq!(
        plan(
            503,
            RuntimeHttpErrorClass::TransientServer,
            RuntimeHttpErrorAction::RetryProfile,
            false,
            false,
            false,
        ),
        RuntimeResponseForwardingAttemptPlan::Overloaded
    );
    assert_eq!(
        plan(
            400,
            RuntimeHttpErrorClass::Other,
            RuntimeHttpErrorAction::PassThrough,
            true,
            true,
            false,
        ),
        RuntimeResponseForwardingAttemptPlan::PreviousResponseNotFound
    );
    assert_eq!(
        plan(
            429,
            RuntimeHttpErrorClass::Quota,
            RuntimeHttpErrorAction::RotateProfile,
            true,
            true,
            true,
        ),
        RuntimeResponseForwardingAttemptPlan::Success {
            note_auth_failure: false,
        }
    );
    assert_eq!(
        plan(
            403,
            RuntimeHttpErrorClass::Other,
            RuntimeHttpErrorAction::PassThrough,
            false,
            true,
            false,
        ),
        RuntimeResponseForwardingAttemptPlan::Success {
            note_auth_failure: true,
        }
    );
}

#[test]
fn live_token_usage_progress_is_cumulative_and_rate_limited() {
    let mut progress = RuntimeTokenUsageProgress::default();
    let start = std::time::Instant::now();
    let usage = |output_tokens| RuntimeTokenUsage {
        input_tokens: 1,
        output_tokens,
        ..RuntimeTokenUsage::default()
    };

    assert_eq!(progress.observe(usage(10), start), Some(usage(10)));
    assert_eq!(progress.observe(usage(20), start), None);
    assert_eq!(
        progress.observe(usage(30), start + std::time::Duration::from_millis(250)),
        Some(usage(30))
    );
    assert_eq!(
        progress.observe(usage(20), start + std::time::Duration::from_secs(1)),
        None
    );
}

#[test]
fn sse_tap_state_emits_cumulative_live_usage_and_final_average() {
    let mut state = RuntimeSseTapState::default();
    let mut effects = state.observe_chunk(
        br#"data: {"type":"response.output_text.delta","usage":{"input_tokens":1,"output_tokens":10}}"#,
    );
    effects.extend(state.observe_chunk(b"\r\n\r\n"));
    let [
        RuntimeSseTapEffect::LogTokenUsageProgress {
            usage,
            generation_ms,
        },
    ] = effects.as_slice()
    else {
        panic!("first output usage should emit live progress");
    };
    assert_eq!(
        *usage,
        RuntimeTokenUsage {
            input_tokens: 1,
            output_tokens: 10,
            ..RuntimeTokenUsage::default()
        }
    );
    assert!(*generation_ms > 0);

    let mut completion = state.observe_chunk(
        br#"data: {"type":"response.completed","response":{"usage":{"input_tokens":1,"output_tokens":20}}}"#,
    );
    completion.extend(state.observe_chunk(b"\r\n\r\n"));
    assert!(matches!(
        completion.as_slice(),
        [RuntimeSseTapEffect::LogTokenUsageWithGeneration {
            usage: RuntimeTokenUsage {
                output_tokens: 20,
                ..
            },
            ..
        }]
    ));
}

#[test]
fn sse_tap_state_rebinds_remembered_response_ids_when_turn_state_arrives() {
    let mut state = RuntimeSseTapState::new(RuntimeSseTapStateInit {
        remembered_response_ids: &["resp-1".to_string()],
        request_previous_response_id: None,
        turn_state: None,
    });

    let effects =
        state.observe_chunk(br#"data: {"type":"response.in_progress","turn_state":"ts-1"}"#);
    assert!(effects.is_empty());

    let effects = state.observe_chunk(b"\r\n\r\n");
    assert_eq!(
        effects,
        vec![RuntimeSseTapEffect::RememberResponseIds {
            response_ids: vec!["resp-1".to_string()],
            turn_state: Some("ts-1".to_string()),
        }]
    );
}

#[test]
fn sse_tap_state_reports_dead_chain_after_previous_response_error() {
    let mut state = RuntimeSseTapState::new(RuntimeSseTapStateInit {
        remembered_response_ids: &["resp-live".to_string()],
        request_previous_response_id: Some("resp-prev"),
        turn_state: None,
    });

    let effects = state.observe_chunk(
            br#"data: {"type":"response.failed","response":{"error":{"code":"previous_response_not_found"}}}"#,
        );
    assert!(effects.is_empty());

    let effects = state.observe_chunk(b"\r\n\r\n");
    assert_eq!(
        effects,
        vec![RuntimeSseTapEffect::ClearDeadResponseBindings {
            response_ids: vec!["resp-live".to_string(), "resp-prev".to_string()],
        }]
    );
}

#[test]
fn sse_tap_state_deduplicates_token_usage_logs() {
    let usage_event = br#"data: {"type":"response.completed","response":{"usage":{"input_tokens":3,"output_tokens":5}}}"#;
    let mut state = RuntimeSseTapState::default();

    let mut effects = state.observe_chunk(usage_event);
    effects.extend(state.observe_chunk(b"\r\n\r\n"));
    effects.extend(state.observe_chunk(usage_event));
    effects.extend(state.observe_chunk(b"\r\n\r\n"));

    assert_eq!(
        effects,
        vec![RuntimeSseTapEffect::LogTokenUsage(RuntimeTokenUsage {
            input_tokens: 3,
            output_tokens: 5,
            ..RuntimeTokenUsage::default()
        })]
    );
}

#[test]
fn sse_tap_state_recognizes_a_split_bom_on_its_first_line_at_eof() {
    let mut state = RuntimeSseTapState::default();
    assert!(state.observe_chunk(b"\xef\xbb").is_empty());
    assert!(state.observe_chunk(b"\xbf").is_empty());
    let effects = state.observe_chunk(
        br#"data: {"type":"response.completed","response":{"usage":{"input_tokens":3,"output_tokens":5}}}"#,
    );
    assert!(effects.is_empty());

    assert_eq!(
        state.finish_pending(),
        vec![RuntimeSseTapEffect::LogTokenUsage(RuntimeTokenUsage {
            input_tokens: 3,
            output_tokens: 5,
            ..RuntimeTokenUsage::default()
        })]
    );
}

#[test]
fn sse_tap_state_marks_generation_timing_only_after_output_begins() {
    let mut state = RuntimeSseTapState::default();
    assert!(
        state
            .observe_chunk(br#"data: {"type":"response.created"}"#)
            .is_empty()
    );
    assert!(state.observe_chunk(b"\r\n\r\n").is_empty());
    assert!(
        state
            .observe_chunk(br#"data: {"type":"response.output_item.added"}"#)
            .is_empty()
    );
    assert!(state.observe_chunk(b"\r\n\r\n").is_empty());
    assert!(
        state
            .observe_chunk(br#"data: {"type":"response.output_text.delta","delta":"hi"}"#)
            .is_empty()
    );
    assert!(state.observe_chunk(b"\r\n\r\n").is_empty());

    let mut effects = state.observe_chunk(
        br#"data: {"type":"response.completed","response":{"usage":{"input_tokens":1,"output_tokens":2}}}"#,
    );
    effects.extend(state.observe_chunk(b"\r\n\r\n"));
    assert!(matches!(
        effects.as_slice(),
        [RuntimeSseTapEffect::LogTokenUsageWithGeneration {
            usage: RuntimeTokenUsage {
                output_tokens: 2,
                ..
            },
            generation_ms: _,
        }]
    ));
    let [RuntimeSseTapEffect::LogTokenUsageWithGeneration { generation_ms, .. }] =
        effects.as_slice()
    else {
        panic!("completion should emit final usage with generation timing");
    };
    assert!(*generation_ms > 0);
}

#[test]
fn compiled_response_header_batch_preserves_first_duplicate_and_unicode_trim() {
    assert_eq!(
        runtime_response_header_value(
            [("x-visit", " \u{3000}\t "), ("X-VISIT", "later-valid"),],
            "X-Visit",
        ),
        None,
        "the first matching name blocks later duplicates even if its value is blank",
    );
    assert_eq!(
        runtime_response_header_value(
            [
                ("x-other", "ignore"),
                ("X-VISIT", " \u{3000}東京 雪 \t"),
                ("x-visit", "later-valid"),
            ],
            "x-visit",
        ),
        Some("東京 雪".to_string()),
    );
    assert_eq!(runtime_response_header_value([], "missing"), None);
}

#[test]
fn compiled_response_header_batch_skips_invalid_binary_values_then_selects_valid_content_type() {
    let invalid = [255_u8, 254];
    let inputs = [
        ("Content-Type", invalid.as_slice()),
        ("Content-Type", b" \t ".as_slice()),
        (
            " CONTENT-TYPE ",
            b"  application/json; charset=utf-8  ".as_slice(),
        ),
        ("content-type", b"text/event-stream".as_slice()),
    ];
    assert_eq!(
        runtime_response_content_type_from_binary_headers(inputs),
        Some("application/json; charset=utf-8"),
    );
    assert_eq!(runtime_response_content_type_from_binary_headers([]), None);
    assert_eq!(
        runtime_response_content_type_from_binary_headers([
            ("x-other", b"text/event-stream".as_slice()),
            ("content-type", invalid.as_slice()),
        ]),
        None,
    );
}

#[test]
fn compiled_response_header_batch_sse_flush_requires_exact_header_name_and_any_sse_value() {
    assert!(runtime_stream_response_should_flush_each_chunk([
        ("x-other", "text/event-stream"),
        ("CONTENT-TYPE", "application/json"),
        ("content-type", "TEXT/EVENT-STREAM; charset=UTF-8"),
    ]));
    assert!(!runtime_stream_response_should_flush_each_chunk([
        (" Content-Type ", "text/event-stream"),
        ("x-content-type", "text/event-stream"),
        ("content-type", "application/json"),
    ]));
    assert!(!runtime_stream_response_should_flush_each_chunk([]));
}
