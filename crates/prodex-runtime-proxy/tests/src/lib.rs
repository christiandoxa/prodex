use super::*;

mod compat_replay;
mod structured_log_render;

#[path = "payload_detection_invalid_previous_response.rs"]
mod payload_detection_invalid_previous_response;

#[test]
fn runtime_proxy_request_debug_redacts_target_headers_and_body() {
    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/responses?api_key=runtime-target-secret".to_string(),
        headers: vec![(
            "Authorization".to_string(),
            "Bearer runtime-header-secret".to_string(),
        )],
        body: b"runtime-body-secret".to_vec(),
    };

    let rendered = format!("{request:?}");
    assert!(rendered.contains("<redacted>"));
    for secret in [
        "runtime-target-secret",
        "runtime-header-secret",
        "runtime-body-secret",
    ] {
        assert!(!rendered.contains(secret));
    }
}

#[test]
fn continuation_identifier_hash_is_stable_and_redacted() {
    let first = runtime_proxy_identifier_hash(Some("resp-secret"));
    let second = runtime_proxy_identifier_hash(Some("resp-secret"));

    assert_eq!(first, second);
    assert!(first.starts_with("sc2:"));
    assert!(!first.contains("resp-secret"));
    assert_eq!(runtime_proxy_identifier_hash(None), "none");
}

#[test]
fn normalizes_prodex_openai_mount_paths() {
    assert_eq!(
        runtime_proxy_normalize_openai_path("/backend-api/prodex/responses?x=1").as_ref(),
        "/backend-api/codex/responses?x=1"
    );
    assert_eq!(
        runtime_proxy_normalize_openai_path("/backend-api/prodex/v1/responses").as_ref(),
        "/backend-api/codex/responses"
    );
    assert_eq!(
        runtime_proxy_normalize_openai_path("/backend-api/prodex/v123/responses").as_ref(),
        "/backend-api/codex/responses"
    );
    assert_eq!(
        runtime_proxy_normalize_openai_path("/backend-api/prodex/v0.2.99/responses").as_ref(),
        "/backend-api/codex/responses"
    );
    assert_eq!(
        runtime_proxy_normalize_openai_path("/backend-api/prodex/victim/responses").as_ref(),
        "/backend-api/codex/victim/responses"
    );
    assert_eq!(
        runtime_proxy_normalize_openai_path("/backend-api/prodex/v/responses").as_ref(),
        "/backend-api/codex/v/responses"
    );
    assert_eq!(
        runtime_proxy_normalize_openai_path("/backend-api/codex/responses").as_ref(),
        "/backend-api/codex/responses"
    );
    assert_eq!(
        runtime_proxy_normalize_openai_path(
            "/backend-api/prodex/realtime/calls?intent=quicksilver&architecture=avas",
        )
        .as_ref(),
        "/backend-api/codex/realtime/calls?intent=quicksilver&architecture=avas"
    );
    assert_eq!(
        runtime_proxy_normalize_openai_path("/backend-api/prodex/live/call-123").as_ref(),
        "/backend-api/codex/live/call-123"
    );
    assert_eq!(
        runtime_proxy_normalize_openai_path("/backend-api/prodex/alpha/search?query=rust").as_ref(),
        "/backend-api/codex/alpha/search?query=rust"
    );
}

#[test]
fn http_only_launch_mount_is_local_and_preserves_runtime_route_classification() {
    for mount in ["/backend-api/prodex", "/backend-api/prodex/v0.2.99"] {
        let path = format!("/_prodex/http{mount}/responses?trace=1");
        assert!(is_runtime_responses_path(&path));
        assert_eq!(
            runtime_proxy_request_lane(&path, false),
            RuntimeRouteKind::Responses
        );
        assert_eq!(
            runtime_proxy_normalize_openai_path(&path).as_ref(),
            "/backend-api/codex/responses?trace=1"
        );
        let compact = format!("/_prodex/http{mount}/responses/compact?trace=1");
        assert!(is_runtime_compact_path(&compact));
        assert_eq!(
            runtime_proxy_normalize_openai_path(&compact).as_ref(),
            "/backend-api/codex/responses/compact?trace=1"
        );
    }
    assert_eq!(
        runtime_proxy_normalize_openai_path("/_prodex/http/v1/models?x=1").as_ref(),
        "/v1/models?x=1"
    );
    for path in [
        "/_prodex/http-extra/backend-api/prodex/responses",
        "/_prodex/http",
        "/_prodex/http?redirect=/backend-api/prodex/responses",
        "/backend-api/codex/responses?redirect=/_prodex/http",
    ] {
        assert_eq!(runtime_proxy_normalize_openai_path(path).as_ref(), path);
    }
}

#[test]
fn classifies_realtime_v3_live_paths() {
    assert!(is_runtime_realtime_call_path("/v1/live"));
    assert!(is_runtime_realtime_websocket_path("/v1/live"));
    assert!(is_runtime_realtime_websocket_path(
        "/backend-api/prodex/live/call-123?intent=quicksilver"
    ));
    assert!(!is_runtime_realtime_call_path("/v1/live/call-123"));
    assert!(!is_runtime_realtime_websocket_path(
        "/v1/live/call-123/extra"
    ));
    for mount in ["/backend-api/codex", "/backend-api/prodex/v0.2.99"] {
        let calls = format!("{mount}/realtime/calls");
        assert!(is_runtime_realtime_call_path(&calls));
        assert!(!is_runtime_realtime_websocket_path(&calls));
        assert!(is_runtime_realtime_websocket_path(&format!(
            "{mount}/realtime?call_id=call-123"
        )));
        assert!(is_runtime_realtime_websocket_path(&format!(
            "{mount}/live/call-123"
        )));
    }
}

#[test]
fn classifies_runtime_proxy_lanes_without_transport_side_effects() {
    assert_eq!(
        runtime_proxy_request_lane("/backend-api/codex/responses", false),
        RuntimeRouteKind::Responses
    );
    assert_eq!(
        runtime_proxy_request_lane("/backend-api/codex/responses/compact", false),
        RuntimeRouteKind::Compact
    );
    assert_eq!(
        runtime_proxy_request_lane("/v1/chat/completions", false),
        RuntimeRouteKind::Responses
    );
    assert_eq!(
        runtime_proxy_request_lane("/backend-api/codex/realtime", true),
        RuntimeRouteKind::Websocket
    );
    assert_eq!(
        runtime_proxy_request_lane("/dashboard", false),
        RuntimeRouteKind::Standard
    );
    assert_eq!(
        runtime_proxy_request_lane("/backend-api/codex/alpha/search", false),
        RuntimeRouteKind::Standard
    );
    assert!(runtime_proxy_request_is_long_lived(
        "/v1/chat/completions",
        false
    ));
}

#[test]
fn extracts_affinity_request_markers_from_json() {
    let body = br#"{
            "previous_response_id": " resp_123 ",
            "prompt_cache_key": " cache-a "
        }"#;
    let value = serde_json::from_slice::<serde_json::Value>(body).unwrap();
    assert_eq!(
        runtime_request_previous_response_id_from_bytes(body).as_deref(),
        Some("resp_123")
    );
    assert_eq!(
        runtime_request_prompt_cache_key_from_value(&value).as_deref(),
        Some("cache-a")
    );
}

#[test]
fn parses_websocket_request_metadata_without_runtime_state() {
    let metadata = parse_runtime_websocket_request_metadata(
        r#"{
                "previous_response_id": "resp_123",
                "session_id": "sess_456",
                "prompt_cache_key": "cache-a",
                "client_metadata": {"x-codex-turn-state": " turn-body "},
                "input": [{"type":"message","content":"continue"}]
            }"#,
    );

    assert_eq!(metadata.previous_response_id.as_deref(), Some("resp_123"));
    assert_eq!(metadata.session_id.as_deref(), Some("sess_456"));
    assert_eq!(metadata.prompt_cache_key.as_deref(), Some("cache-a"));
    assert_eq!(metadata.turn_state.as_deref(), Some("turn-body"));
    assert!(!metadata.requires_previous_response_affinity);
    assert_eq!(
        metadata.previous_response_fresh_fallback_shape,
        Some(RuntimePreviousResponseFreshFallbackShape::ContextDependentContinuation)
    );
}

#[test]
fn parses_top_level_websocket_turn_state_for_forward_compatibility() {
    let metadata = parse_runtime_websocket_request_metadata(
        r#"{
                "x-codex-turn-state": " turn-top ",
                "client_metadata": {"x-codex-turn-state": "turn-body"}
            }"#,
    );

    assert_eq!(metadata.turn_state.as_deref(), Some("turn-top"));
}

#[test]
fn locks_previous_response_affinity_for_tool_outputs() {
    let value = serde_json::json!({
        "previous_response_id": "resp_123",
        "input": [{"type": "function_call_output", "call_id": "call_1"}]
    });

    assert!(runtime_request_value_requires_previous_response_affinity(
        &value
    ));
    assert_eq!(
        runtime_request_value_previous_response_fresh_fallback_shape(&value),
        Some(RuntimePreviousResponseFreshFallbackShape::ToolOutputOnly)
    );
}

#[test]
fn post_compaction_full_history_is_reconstructable_and_turn_state_can_be_scrubbed() {
    let request_text = r#"{
        "type":"response.create",
        "model":"gpt-6-luna",
        "input":[
            {"type":"message","role":"user","content":"compacted history"},
            {"type":"message","role":"assistant","content":"completed work"},
            {"type":"message","role":"user","content":"continue"}
        ],
        "client_metadata":{"x-codex-turn-state":"turn-post-compact"}
    }"#;
    assert!(
        runtime_request_text_has_reconstructable_full_history(request_text),
        "post-compaction user/assistant/user history must be recognized as replayable"
    );

    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/backend-api/codex/responses".to_string(),
        headers: vec![
            (
                "x-codex-turn-state".to_string(),
                "turn-post-compact".to_string(),
            ),
            ("Content-Type".to_string(), "application/json".to_string()),
        ],
        body: request_text.as_bytes().to_vec(),
    };
    assert!(runtime_request_has_reconstructable_full_history(&request));
    let scrubbed = runtime_request_without_turn_state(&request);
    assert!(runtime_request_turn_state(&scrubbed).is_none());
    let body: serde_json::Value = serde_json::from_slice(&scrubbed.body).unwrap();
    assert_eq!(
        body.get("client_metadata")
            .and_then(|value| value.get("x-codex-turn-state")),
        None
    );
}

#[test]
fn explicit_session_header_wins_over_body_session() {
    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/backend-api/codex/responses".to_string(),
        headers: vec![("session_id".to_string(), " header-session ".to_string())],
        body: br#"{"session_id":"body-session"}"#.to_vec(),
    };

    assert_eq!(
        runtime_request_explicit_session_id(&request).as_deref(),
        Some("header-session")
    );
    assert_eq!(
        runtime_request_session_id(&request).as_deref(),
        Some("header-session")
    );
}

#[test]
fn codex_session_id_header_wins_over_body_session() {
    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/backend-api/codex/responses".to_string(),
        headers: vec![("session-id".to_string(), " codex-session ".to_string())],
        body: br#"{"session_id":"body-session"}"#.to_vec(),
    };

    assert_eq!(
        runtime_request_explicit_session_id(&request).as_deref(),
        Some("codex-session")
    );
    assert_eq!(
        runtime_request_session_id(&request).as_deref(),
        Some("codex-session")
    );
}

#[test]
fn explicit_session_headers_keep_legacy_precedence() {
    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/backend-api/codex/responses".to_string(),
        headers: vec![
            ("x-session-id".to_string(), "x-session".to_string()),
            ("session-id".to_string(), "codex-session".to_string()),
            ("session_id".to_string(), "legacy-session".to_string()),
        ],
        body: Vec::new(),
    };

    assert_eq!(
        runtime_request_explicit_session_id(&request).as_deref(),
        Some("legacy-session")
    );
}

#[test]
fn explicit_session_ids_require_a_session_header() {
    for (headers, body, explicit, session) in [
        (
            vec![("x-session-id", " realtime-session ")],
            "",
            Some("realtime-session"),
            "realtime-session",
        ),
        (
            vec![("x-codex-turn-metadata", r#"{"session_id":"turn-session"}"#)],
            "",
            None,
            "turn-session",
        ),
        (
            vec![],
            r#"{"session_id":"body-session"}"#,
            None,
            "body-session",
        ),
    ] {
        let request = RuntimeProxyRequest {
            method: "POST".to_string(),
            path_and_query: "/backend-api/codex/responses".to_string(),
            headers: headers
                .into_iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            body: body.as_bytes().to_vec(),
        };

        assert_eq!(
            runtime_request_explicit_session_id(&request).as_deref(),
            explicit
        );
        assert_eq!(
            runtime_request_session_id(&request).as_deref(),
            Some(session)
        );
    }
}

#[test]
fn strips_previous_response_id_from_request_body_for_fresh_retry() {
    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/backend-api/codex/responses".to_string(),
        headers: vec![("x-test".to_string(), "keep".to_string())],
        body: br#"{"model":"gpt-5.5","previous_response_id":"resp_old","input":"again"}"#.to_vec(),
    };

    let rewritten = runtime_request_without_previous_response_id(&request)
        .expect("previous_response_id should be removable");
    let value = serde_json::from_slice::<serde_json::Value>(&rewritten.body).unwrap();

    assert_eq!(rewritten.headers, request.headers);
    assert_eq!(
        value.get("model").and_then(serde_json::Value::as_str),
        Some("gpt-5.5")
    );
    assert_eq!(
        value.get("input").and_then(serde_json::Value::as_str),
        Some("again")
    );
    assert!(value.get("previous_response_id").is_none());
    assert!(runtime_request_without_previous_response_id(&rewritten).is_none());
}

#[test]
fn full_history_fallback_preserves_context_and_session_metadata() {
    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/backend-api/codex/responses".to_string(),
        headers: vec![("session_id".to_string(), "sess-1".to_string())],
        body: br#"{"model":"gpt-5.6","reasoning":{"effort":"max"},"previous_response_id":"resp-old","context_window_id":"ctx-before-compact","input":[{"type":"message","role":"assistant","content":"earlier result"},{"type":"compaction","encrypted_content":"compact-context"},{"type":"message","role":"user","content":"continue"}],"client_metadata":{"turn_id":"turn-1","context_window_id":"ctx-before-compact"}}"#.to_vec(),
    };

    let fallback = runtime_request_full_history_without_previous_response_id(&request)
        .expect("array input should support full-history recovery");
    let value = serde_json::from_slice::<serde_json::Value>(&fallback.body).unwrap();

    assert_eq!(fallback.headers, request.headers);
    assert!(value.get("previous_response_id").is_none());
    assert_eq!(value["input"][0]["role"], "assistant");
    assert_eq!(value["input"][1]["type"], "compaction");
    assert_eq!(value["input"][2]["role"], "user");
    assert_eq!(value["model"], "gpt-5.6");
    assert_eq!(value["reasoning"]["effort"], "max");
    assert_eq!(value["client_metadata"]["turn_id"], "turn-1");
    assert_eq!(value["context_window_id"], "ctx-before-compact");
    assert_eq!(
        value["client_metadata"]["context_window_id"],
        "ctx-before-compact"
    );
}

#[test]
fn full_history_fallback_rejects_unidentified_partial_clients() {
    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/backend-api/codex/responses".to_string(),
        headers: Vec::new(),
        body: br#"{"previous_response_id":"resp-old","input":[{"type":"message"}]}"#.to_vec(),
    };

    assert!(runtime_request_full_history_without_previous_response_id(&request).is_none());
}

#[test]
fn full_history_fallback_rejects_single_item_incremental_context() {
    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/backend-api/codex/responses".to_string(),
        headers: vec![("session_id".to_string(), "sess-1".to_string())],
        body: br#"{"previous_response_id":"resp-old","input":[{"type":"message"}]}"#.to_vec(),
    };

    assert!(runtime_request_full_history_without_previous_response_id(&request).is_none());
}

#[test]
fn full_history_fallback_rejects_multi_item_tool_delta() {
    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/backend-api/codex/responses".to_string(),
        headers: vec![("session_id".to_string(), "sess-1".to_string())],
        body: br#"{"previous_response_id":"resp-old","input":[{"type":"function_call","call_id":"call-1"},{"type":"function_call_output","call_id":"call-1","output":"done"}]}"#.to_vec(),
    };

    assert!(runtime_request_full_history_without_previous_response_id(&request).is_none());
}

#[test]
fn strips_previous_response_id_from_websocket_text_for_fresh_retry() {
    let rewritten = runtime_request_text_without_previous_response_id(
        r#"{"type":"response.create","previous_response_id":"resp_old","input":[]}"#,
    )
    .expect("previous_response_id should be removable");
    let value = serde_json::from_str::<serde_json::Value>(&rewritten).unwrap();

    assert_eq!(
        value.get("type").and_then(serde_json::Value::as_str),
        Some("response.create")
    );
    assert!(value.get("previous_response_id").is_none());
    assert!(runtime_request_text_without_previous_response_id(&rewritten).is_none());
}

#[test]
fn structured_log_round_trips_quoted_values() {
    let message = runtime_proxy_structured_log_message(
        "event\nname",
        [
            runtime_proxy_log_field("request", "7"),
            runtime_proxy_log_field("bad key", "skip"),
            runtime_proxy_log_field("profile", "alpha beta"),
            runtime_proxy_log_field("note", "line\rbreak"),
        ],
    );

    assert_eq!(
        message,
        "event name request=7 profile=\"alpha beta\" note=\"line break\""
    );

    let fields = runtime_proxy_log_fields(&message);
    assert_eq!(fields.get("request").map(String::as_str), Some("7"));
    assert_eq!(
        fields.get("profile").map(String::as_str),
        Some("alpha beta")
    );
    assert_eq!(fields.get("note").map(String::as_str), Some("line break"));
    assert!(!fields.contains_key("bad key"));
    assert_eq!(runtime_proxy_log_event(&message), Some("event"));
}

#[test]
fn typed_log_event_preserves_order_and_quoted_fields() {
    let message = runtime_proxy_structured_log_message(
        "stream_read_error",
        [
            runtime_proxy_log_field("profile", "alpha beta"),
            runtime_proxy_log_field("empty", ""),
            runtime_proxy_log_field("note", r#"bad "quote" \ slash"#),
        ],
    );

    assert_eq!(
        message,
        r#"stream_read_error profile="alpha beta" empty="" note="bad \"quote\" \\ slash""#
    );

    let parsed = runtime_proxy_parse_log_event(&message).unwrap();
    assert_eq!(parsed.event(), "stream_read_error");
    assert_eq!(
        parsed
            .fields()
            .iter()
            .map(|field| (field.key(), field.value()))
            .collect::<Vec<_>>(),
        vec![
            ("profile", "alpha beta"),
            ("empty", ""),
            ("note", r#"bad "quote" \ slash"#),
        ]
    );
    assert_eq!(parsed.render_message(), message);
}

#[test]
fn structured_log_redacts_sensitive_fields_and_location_secrets() {
    let message = runtime_proxy_structured_log_message(
        "request_captured",
        [
            runtime_proxy_log_field(
                "path",
                "/v1/responses?token=query-secret-sentinel#fragment-secret-sentinel",
            ),
            runtime_proxy_log_field(
                "upstream_url",
                "https://user:password-secret-sentinel@example.com/v1?key=query-secret-sentinel",
            ),
            runtime_proxy_log_field("access_token", "token-secret-sentinel"),
            runtime_proxy_log_field("error", "Authorization: Bearer bearer-secret-sentinel"),
            runtime_proxy_log_field("message", "user@example.com failed"),
            runtime_proxy_log_field("detail", "upstream_timeout"),
        ],
    );

    assert!(message.contains("path=/v1/responses"), "{message}");
    assert!(
        message.contains("upstream_url=https://<redacted>@example.com/v1"),
        "{message}"
    );
    assert!(message.contains("access_token=<redacted>"), "{message}");
    assert!(message.contains("error=<redacted>"), "{message}");
    assert!(message.contains("message=<redacted>"), "{message}");
    assert!(message.contains("detail=upstream_timeout"), "{message}");
    assert!(!message.contains("secret-sentinel"), "{message}");
}

#[test]
fn structured_logs_sanitize_controls_and_redact_secret_like_telemetry() {
    let message = runtime_proxy_structured_log_message(
        "stream_read_error\u{1b}[31m",
        [
            runtime_proxy_log_field("reason", "upstream\u{1b}[2J"),
            runtime_proxy_log_field("authorization", "Bearer fixture-secret-sentinel"),
        ],
    );

    assert!(
        !message
            .chars()
            .any(|character| character.is_control() || character == '\u{7f}')
    );
    assert!(!message.contains("fixture-secret-sentinel"), "{message}");
    assert!(message.contains("authorization=<redacted>"), "{message}");
}
