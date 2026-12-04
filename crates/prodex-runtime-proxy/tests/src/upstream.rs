use super::*;

#[test]
fn upstream_url_preserves_backend_api_mount() {
    assert_eq!(
        runtime_proxy_upstream_url(
            "https://chatgpt.com/backend-api",
            "/backend-api/prodex/responses?x=1",
        ),
        "https://chatgpt.com/backend-api/codex/responses?x=1"
    );
}

#[test]
fn upstream_url_only_strips_backend_api_for_exact_mount_suffix() {
    assert_eq!(
        runtime_proxy_upstream_url(
            "https://example.test/backend-api-v2",
            "/backend-api/prodex/responses?x=1",
        ),
        "https://example.test/backend-api-v2/backend-api/codex/responses?x=1"
    );
    assert_eq!(
        runtime_proxy_upstream_url(
            "https://chatgpt.com/backend-api",
            "/backend-api-v2/prodex/responses?x=1",
        ),
        "https://chatgpt.com/backend-api/backend-api-v2/prodex/responses?x=1"
    );
}

#[test]
fn upstream_url_joins_plain_base_url() {
    assert_eq!(
        runtime_proxy_upstream_url("https://example.test/", "responses"),
        "https://example.test/responses"
    );
    assert_eq!(
        runtime_proxy_upstream_url("https://example.test", "/responses"),
        "https://example.test/responses"
    );
}

#[test]
fn upstream_url_neutralizes_dot_segments_before_url_parsing_can_escape_mount() {
    assert_eq!(
        runtime_proxy_upstream_url(
            "https://chatgpt.com/backend-api",
            "/backend-api/prodex/../wham/usage?x=1",
        ),
        "https://chatgpt.com/backend-api/codex/%252e%252e/wham/usage?x=1"
    );
    assert_eq!(
        runtime_proxy_upstream_url(
            "https://chatgpt.com/backend-api",
            "/backend-api/prodex/%2e%2e/wham/usage",
        ),
        "https://chatgpt.com/backend-api/codex/%252e%252e/wham/usage"
    );
}

#[test]
fn request_header_skip_list_preserves_codex_metadata_headers() {
    for header in [
        "session_id",
        "x-openai-subagent",
        "x-openai-memgen-request",
        "x-codex-installation-id",
        "x-codex-turn-state",
        "x-codex-routing-hint",
        "x-codex-turn-metadata",
        "x-codex-parent-thread-id",
        "x-codex-window-id",
        "x-client-request-id",
        "x-codex-beta-features",
        "x-oai-attestation",
        "x-responsesapi-include-timing-metrics",
        "x-openai-internal-codex-responses-lite",
        "x-codex-ws-stream-request-start-ms",
        "OpenAI-Beta",
        "User-Agent",
    ] {
        assert!(
            !should_skip_runtime_request_header(header),
            "runtime proxy should preserve upstream Codex metadata header {header}"
        );
    }
}

#[test]
fn request_header_skip_list_preserves_codex_rust_0_131_and_newer_passthrough_headers() {
    for header in [
        "session-id",
        "thread-id",
        "x-codex-parent-thread-id",
        "x-codex-window-id",
        "x-codex-exclude",
        "x-codex-exclude-stream-fields",
        "x-codex-inference-call-id",
        "X-OpenAI-Product-Sku",
        "x-codex-ws-stream-request-start-ms",
        "ws_request_header_x_openai_internal_codex_responses_lite",
    ] {
        assert!(
            !should_skip_runtime_request_header(header),
            "runtime proxy should preserve Codex passthrough header {header}"
        );
    }
}

#[test]
fn request_header_skip_list_replaces_auth_and_transport_headers() {
    for header in [
        "Authorization",
        "ChatGPT-Account-Id",
        "Connection",
        "Content-Length",
        "Host",
        "Keep-Alive",
        "Proxy-Authenticate",
        "Proxy-Authorization",
        "TE",
        "Trailer",
        "Transfer-Encoding",
        "Upgrade",
        "sec-websocket-key",
        "x-prodex-internal-request-origin",
    ] {
        assert!(
            should_skip_runtime_request_header(header),
            "runtime proxy should not forward local/auth header {header}"
        );
    }
}

#[test]
fn local_rewrite_retains_credentials_until_replaced_and_uses_ascii_boundaries() {
    for header in ["Authorization", "CHATGPT-ACCOUNT-ID"] {
        assert!(!should_skip_runtime_local_rewrite_request_header(
            header, false
        ));
        assert!(should_skip_runtime_local_rewrite_request_header(
            header, true
        ));
    }
    assert!(should_skip_runtime_local_rewrite_request_header(
        "\0Host\t", false
    ));
    assert!(!should_skip_runtime_request_header("\0Host\t"));
    assert!(should_skip_runtime_request_header("\u{2003}Host"));
    assert!(!should_skip_runtime_local_rewrite_request_header(
        "\u{2003}Host",
        false
    ));
}

#[test]
fn transport_header_classifier_keeps_auth_and_codex_metadata_separate() {
    for header in [" Connection ", "TRANSFER-ENCODING", "Sec-WebSocket-Key"] {
        assert!(
            is_runtime_transport_local_request_header(header),
            "{header}"
        );
    }
    for header in [
        "Authorization",
        "ChatGPT-Account-Id",
        "session_id",
        "x-codex-turn-state",
        "User-Agent",
    ] {
        assert!(
            !is_runtime_transport_local_request_header(header),
            "{header} is not transport-local"
        );
    }
    assert!(is_prodex_internal_request_header(
        "X-Prodex-Internal-Request-Origin"
    ));
    assert!(!is_prodex_internal_request_header("x-codex-turn-state"));
}

#[test]
fn request_header_forwarding_strips_connection_named_headers() {
    let headers = runtime_forward_request_headers([
        ("Connection", "keep-alive, X-Local-Hop"),
        ("X-Local-Hop", "strip-me"),
        ("x-codex-turn-state", "keep-me"),
        ("User-Agent", "codex-cli-test"),
    ]);

    assert_eq!(
        headers,
        vec![
            ("x-codex-turn-state", "keep-me"),
            ("User-Agent", "codex-cli-test"),
        ]
    );
}

#[test]
fn connection_header_tokens_preserve_unicode_trim_casing_duplicates_and_metadata() {
    let headers = [
        (
            "Connection",
            "\u{2003}X-One\u{00a0}, x-one, bad name, X-Two",
        ),
        ("cOnNeCtIoN", "\u{3000}X-Three\u{2028},bad/segment,,"),
        (" Connection ", "x-codex-turn-state"),
        ("X-One", "drop"),
        ("X-Two", "drop"),
        ("X-Three", "drop"),
        ("x-codex-turn-state", "keep-state"),
        ("session_id", "keep-session"),
        ("User-Agent", "codex-test"),
    ];
    assert_eq!(
        runtime_connection_header_tokens(headers),
        ["X-One", "x-one", "X-Two", "X-Three"]
    );
    let many_tokens = "x, ".repeat(20_000);
    let tokens = runtime_connection_header_tokens([("Connection", many_tokens.as_str())]);
    assert_eq!(tokens.len(), 20_000);
    assert!(tokens.iter().all(|token| token == "x"));
    assert_eq!(
        runtime_forward_request_headers(headers),
        vec![
            ("x-codex-turn-state", "keep-state"),
            ("session_id", "keep-session"),
            ("User-Agent", "codex-test"),
        ]
    );
}

#[test]
fn effective_user_agent_ignores_empty_values() {
    assert_eq!(
        runtime_proxy_effective_user_agent(&[
            ("User-Agent".to_string(), String::new()),
            ("x-test".to_string(), "value".to_string()),
        ]),
        None
    );
    assert_eq!(
        runtime_proxy_effective_user_agent(&[(
            "user-agent".to_string(),
            "codex-cli-test".to_string(),
        )]),
        Some("codex-cli-test")
    );
}

#[test]
fn runtime_request_target_caller_preserves_valid_queries_and_encoded_segments() {
    for value in [
        "/v1/responses",
        "/v1/items?query=./..",
        "/v1/%41",
        "/v1/items?query=%2f%00",
        "/v1/items?query=\\literal",
        &format!("/{}", "x".repeat(8 * 1024 - 1)),
    ] {
        assert!(request_target_is_valid(value), "value={value:?}");
    }
}

#[test]
fn runtime_request_target_caller_rejects_ambiguous_or_malformed_targets() {
    for value in [
        "",
        "responses",
        "//v1/responses",
        "/v1//responses",
        "/v1/./responses",
        "/v1/../responses",
        "/v1/%2fresponses",
        "/v1/%2E/responses",
        "/v1/%25responses",
        "/v1/%zz",
        "/v1/%00",
        "/v1/%7f",
        "/v1/%3f",
        "/v1/\\responses",
        "/v1/items?query=%z1",
        "/v1/%",
        "/v1/responses#fragment",
        "/v1/responses\n",
        "\u{00e9}",
        &format!("/{}", "x".repeat(8 * 1024)),
    ] {
        assert!(!request_target_is_valid(value), "value={value:?}");
    }
}
