use super::*;

fn attempt_runtime_websocket_request(
    attempt: RuntimeWebsocketAttemptRequest<'_>,
) -> Result<RuntimeWebsocketAttempt> {
    let hard_affinity = attempt.request_previous_response_id.is_some()
        || attempt.request_session_id.is_some()
        || attempt.request_turn_state.is_some()
        || attempt.turn_state_override.is_some()
        || attempt.websocket_session.profile_name.as_deref() == Some(attempt.profile_name);
    attempt_runtime_websocket_request_with_hard_affinity(attempt, hard_affinity)
}

#[path = "websocket/connect.rs"]
mod connect;
#[path = "websocket/control.rs"]
mod control;
mod guardian {
    use super::*;
    use tungstenite::http::{HeaderMap, HeaderValue, header::SET_COOKIE};

    #[test]
    fn guardian_builds_reviewer_handshake_from_parent_snapshot() {
        let shared = websocket_test_shared("guardian-pin-handshake");
        let upstream_url = format!(
            "{}/codex/responses",
            crate::DEFAULT_CHATGPT_BASE_URL.replacen("https://", "wss://", 1)
        );
        let mut parent_headers = HeaderMap::new();
        parent_headers.insert(
            SET_COOKIE,
            HeaderValue::from_static("__oailb=parent; Path=/; Secure"),
        );
        let pin = std::sync::Arc::new(
            prodex_runtime_cookies::RuntimeProxyRoutingPin::from_handshake(
                &upstream_url,
                &parent_headers,
            )
            .unwrap(),
        );
        runtime_proxy_remember_guardian_pins(&shared, "main", &["resp-parent".into()], Some(&pin));
        let mut later_headers = HeaderMap::new();
        later_headers.insert(
            SET_COOKIE,
            HeaderValue::from_static("__oailb=later; Path=/; Secure"),
        );
        runtime_proxy_capture_websocket_cookies(&shared, "main", &upstream_url, &later_headers);
        let handshake = RuntimeProxyRequest {
            method: "GET".into(),
            path_and_query: "/backend-api/prodex/responses".into(),
            headers: vec![
                ("x-codex-guardian".into(), "reviewer".into()),
                ("cookie".into(), "other=keep".into()),
            ],
            body: Vec::new(),
        };
        let request_text = r#"{"client_metadata":{"parent_response_id":"resp-parent"}}"#;
        let id = runtime_guardian_parent_response_id(&handshake, request_text).unwrap();
        let selected_pin = runtime_proxy_guardian_pin(&shared, "main", &id).unwrap();
        let request = super::super::super::build_runtime_proxy_websocket_request(
            &handshake,
            &shared,
            "main",
            None,
            Some(&selected_pin),
            UsageAuth {
                access_token: "test-token".into(),
                account_id: None,
                refresh_token: None,
                expires_at: None,
                last_refresh: None,
            },
            &upstream_url,
        )
        .unwrap();
        assert_eq!(request.headers()["cookie"], "other=keep; __oailb=parent");
        assert!(request.headers()["cookie"].is_sensitive());
        assert_eq!(request.headers()["x-codex-guardian"], "reviewer");
        assert!(runtime_proxy_guardian_pin(&shared, "second", &id).is_none());
    }
}
#[path = "websocket/message_size.rs"]
mod message_size;
#[path = "websocket/precommit_hold.rs"]
mod precommit_hold;
#[path = "websocket/precommit_regressions.rs"]
mod precommit_regressions;
#[path = "websocket/recovery_lifecycle.rs"]
mod recovery_lifecycle;
#[path = "websocket/transport_recovery.rs"]
mod transport_recovery;

pub(super) fn websocket_test_log_path(name: &str) -> PathBuf {
    static NEXT_LOG_ID: AtomicU64 = AtomicU64::new(1);
    let path = std::env::temp_dir().join(format!(
        "prodex-websocket-{name}-{}-{}.log",
        std::process::id(),
        NEXT_LOG_ID.fetch_add(1, Ordering::Relaxed)
    ));
    prepare_runtime_proxy_test_log_path(&path);
    path
}

pub(super) fn read_websocket_test_log_after_marker(log_path: &Path, marker: &str) -> String {
    let started_at = Instant::now();
    loop {
        runtime_proxy_flush_logs_for_path(log_path).expect("websocket test log should flush");
        let log = std::fs::read_to_string(log_path).unwrap_or_default();
        if log.contains(marker) || started_at.elapsed() >= Duration::from_secs(1) {
            return log;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

pub(super) fn websocket_test_local_pair() -> (RuntimeLocalWebSocket, RuntimeUpstreamWebSocket) {
    let listener =
        std::net::TcpListener::bind("127.0.0.1:0").expect("test websocket listener should bind");
    let addr = listener
        .local_addr()
        .expect("test websocket listener should expose address");
    let client = thread::spawn(move || {
        let (socket, _response) = tungstenite::client_tls_with_config(
            format!("ws://{addr}"),
            crate::proxy_config::stream::ProxyStream::from(
                std::net::TcpStream::connect(addr).unwrap(),
            ),
            None,
            None,
        )
        .expect("test websocket client connect");
        socket
    });
    let (server_stream, _addr) = listener
        .accept()
        .expect("test websocket server should accept connection");
    let local_socket =
        tungstenite::accept(Box::new(server_stream) as Box<dyn TinyReadWrite + Send>)
            .expect("test websocket server handshake");
    let client_socket = client
        .join()
        .expect("test websocket client thread should join");
    (local_socket, client_socket)
}

#[test]
fn websocket_session_rejects_binary_replies_to_ping_and_closes() {
    let _guard = acquire_test_runtime_lock();
    let (mut local_socket, mut client_socket) = websocket_test_local_pair();
    let shared = websocket_test_shared("read-loop");
    let handshake_request = RuntimeProxyRequest {
        method: "GET".to_string(),
        path_and_query: "/backend-api/prodex/responses".to_string(),
        headers: Vec::new(),
        body: Vec::new(),
    };
    let worker = thread::spawn(move || {
        run_runtime_proxy_websocket_session(
            1,
            &mut local_socket,
            &handshake_request,
            &shared,
            false,
        )
    });

    client_socket
        .send(WsMessage::Binary(b"unsupported".to_vec().into()))
        .expect("client binary frame should send");
    let error = client_socket
        .read()
        .expect("binary rejection should arrive")
        .into_text()
        .expect("binary rejection should be a text frame");
    let error: serde_json::Value = serde_json::from_str(error.as_str()).unwrap();
    assert_eq!(error["type"], "error");
    assert_eq!(error["status"], 400);
    assert_eq!(error["error"]["code"], "invalid_request_error");
    client_socket
        .send(WsMessage::Ping("probe".into()))
        .expect("client ping should send");
    assert!(matches!(
        client_socket.read().expect("client pong should arrive"),
        WsMessage::Pong(payload) if payload.as_ref() == b"probe"
    ));
    client_socket
        .send(WsMessage::Close(None))
        .expect("client close should send");

    worker
        .join()
        .expect("websocket read-loop worker should join")
        .expect("websocket read-loop should classify ping and close successfully");
}

pub(super) fn websocket_test_shared(name: &str) -> RuntimeRotationProxyShared {
    let root = std::env::temp_dir().join(format!("prodex-websocket-{name}-{}", std::process::id()));
    let paths = AppPaths {
        state_file: root.join("state.json"),
        managed_profiles_root: root.join("profiles"),
        shared_codex_root: root.join("shared-codex"),
        legacy_shared_codex_root: root.join("shared"),
        root,
    };

    RuntimeRotationProxyShared {
        precommit_deadline: None,
        smart_context_engine: std::sync::Arc::new(crate::RuntimeSmartContextEngine::default()),
        runtime_config: Arc::new(crate::RuntimeConfig::compatibility_current()),
        upstream_no_proxy: false,
        auto_redeem_enabled: false,
        compact_client: reqwest::Client::new(),
        async_client: reqwest::Client::new(),
        async_runtime: Arc::new(
            TokioRuntimeBuilder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime"),
        ),
        runtime: Arc::new(Mutex::new(RuntimeRotationState {
            paths,
            state: AppState::default(),
            upstream_base_url: "http://127.0.0.1".to_string(),
            include_code_review: false,
            current_profile: "main".to_string(),
            profile_usage_auth: BTreeMap::new(),
            turn_state_bindings: BTreeMap::new(),
            session_id_bindings: BTreeMap::new(),
            continuation_statuses: RuntimeContinuationStatuses::default(),
            profile_probe_cache: BTreeMap::new(),
            profile_usage_snapshots: BTreeMap::new(),
            profile_retry_backoff_until: BTreeMap::new(),
            profile_transport_backoff_until: BTreeMap::new(),
            profile_route_circuit_open_until: BTreeMap::new(),
            profile_backoff_updated_at: BTreeMap::new(),
            profile_health: BTreeMap::new(),
        })),
        log_path: websocket_test_log_path(name),
        request_sequence: Arc::new(AtomicU64::new(1)),
        state_save_revision: Arc::new(AtomicU64::new(0)),
        local_overload_backoff_until: Arc::new(AtomicU64::new(0)),
        active_request_count: Arc::new(AtomicUsize::new(0)),
        active_request_limit: 8,
        runtime_state_lock_wait_counters:
            RuntimeRotationProxyShared::new_runtime_state_lock_wait_counters(),
        lane_admission: RuntimeProxyLaneAdmission::new(RuntimeProxyLaneLimits {
            responses: 8,
            compact: 8,
            websocket: 8,
            standard: 8,
        }),
    }
}

pub(super) fn websocket_test_shared_with_main_profile(
    name: &str,
    upstream_addr: std::net::SocketAddr,
) -> RuntimeRotationProxyShared {
    let shared = websocket_test_shared(name);
    let auth_location = {
        let mut runtime = shared
            .runtime
            .lock()
            .expect("runtime state should not be poisoned");
        runtime.upstream_base_url = format!("http://{upstream_addr}");
        let codex_home = runtime.paths.root.join("main-home");
        runtime.state.profiles.insert(
            "main".to_string(),
            ProfileEntry {
                codex_home: codex_home.clone(),
                managed: true,
                email: None,
                provider: ProfileProvider::Openai,
            },
        );
        let auth_location = secret_store::auth_json_location(&codex_home);
        let now = Local::now().timestamp();
        runtime.profile_usage_auth.insert(
            "main".to_string(),
            RuntimeProfileUsageAuthCacheEntry {
                auth: UsageAuth {
                    access_token: "test-token".to_string(),
                    account_id: None,
                    refresh_token: None,
                    expires_at: None,
                    last_refresh: None,
                },
                checked_at: now,
                generation: 0,
            },
        );
        runtime.profile_usage_snapshots.insert(
            "main".to_string(),
            RuntimeProfileUsageSnapshot {
                checked_at: now,
                plan_type: None,
                five_hour_status: RuntimeQuotaWindowStatus::Ready,
                five_hour_remaining_percent: 100,
                five_hour_reset_at: now + 18_000,
                weekly_status: RuntimeQuotaWindowStatus::Ready,
                weekly_remaining_percent: 100,
                weekly_reset_at: now + 604_800,
            },
        );
        auth_location
    };
    if let secret_store::SecretLocation::File(path) = &auth_location {
        let _ = std::fs::remove_file(path);
    }
    shared
}

pub(super) fn websocket_unused_local_addr() -> std::net::SocketAddr {
    let listener =
        std::net::TcpListener::bind("127.0.0.1:0").expect("unused local listener should bind");
    listener
        .local_addr()
        .expect("unused local listener should expose address")
}

#[test]
fn websocket_response_completion_classifier_is_mojo_owned() {
    assert!(
        prodex_mojo_core::json::runtime_response_event_is_completed(Some("response.completed"))
            .expect("Mojo response event classification should succeed")
    );
    assert!(
        !prodex_mojo_core::json::runtime_response_event_is_completed(Some("response.failed"))
            .expect("Mojo response event classification should succeed")
    );
    assert!(
        !prodex_mojo_core::json::runtime_response_event_is_completed(None)
            .expect("Mojo response event classification should accept absent events")
    );
}

#[test]
fn websocket_response_frame_plan_reaches_live_consumer_once() {
    let _guard = acquire_test_runtime_lock();
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .expect("upstream websocket listener should bind");
    let upstream_addr = listener
        .local_addr()
        .expect("upstream websocket listener should expose address");
    // Keep the mock connection alive until the real consumer observes the
    // terminal frame. Dropping it with an unread automatic Pong can reset the
    // TCP connection on Windows before response.completed is consumed.
    let (release_upstream, keep_upstream_alive) = std::sync::mpsc::channel();
    let upstream = thread::spawn(move || {
        let (stream, _) = listener
            .accept()
            .expect("upstream websocket should accept connection");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("upstream pong wait should be bounded");
        let mut socket = tungstenite::accept(stream).expect("upstream websocket handshake");
        let _request = socket
            .read()
            .expect("upstream websocket should receive request");
        socket
            .send(WsMessage::Text(String::new().into()))
            .expect("upstream should send an empty text boundary");
        socket
            .send(WsMessage::Ping("upstream-keepalive".into()))
            .expect("upstream should send a keepalive ping");
        socket
            .send(WsMessage::Text(
                r#"{"type":"response.created","response":{"id":"resp-frame-plan"}}"#.into(),
            ))
            .expect("upstream should send a prelude frame");
        socket
            .send(WsMessage::Text(
                r#"{"type":"response.output_text.delta","delta":"ok"}"#.into(),
            ))
            .expect("upstream should send first meaningful output");
        socket
            .send(WsMessage::Text(
                r#"{"type":"response.completed","response":{"id":"resp-frame-plan"}}"#.into(),
            ))
            .expect("upstream should send a terminal frame");
        assert!(
            matches!(
                socket.read().expect("consumer should acknowledge upstream ping"),
                WsMessage::Pong(payload) if payload.as_ref() == b"upstream-keepalive"
            ),
            "upstream must drain the control-frame reply before teardown"
        );
        keep_upstream_alive
            .recv_timeout(Duration::from_secs(10))
            .expect("consumer should finish assertions before upstream teardown");
    });

    let shared = websocket_test_shared_with_main_profile("frame-plan-consumer", upstream_addr);
    let (mut local_socket, mut client_socket) = websocket_test_local_pair();
    // The real consumer sends keepalive Ping frames when scheduling is slow.
    // Reproduce that legal interleaving without relying on platform timing.
    local_socket
        .send(WsMessage::Ping("downstream-control-fixture".into()))
        .expect("fixture keepalive should reach the client");
    let handshake_request = RuntimeProxyRequest {
        method: "GET".to_string(),
        path_and_query: "/backend-api/prodex/responses".to_string(),
        headers: Vec::new(),
        body: Vec::new(),
    };
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let attempt = attempt_runtime_websocket_request(RuntimeWebsocketAttemptRequest {
        request_id: 903,
        local_socket: &mut local_socket,
        handshake_request: &handshake_request,
        request_text: r#"{"type":"response.create"}"#,
        request_previous_response_id: None,
        request_prompt_cache_key: None,
        request_session_id: None,
        request_turn_state: None,
        shared: &shared,
        websocket_session: &mut websocket_session,
        profile_name: "main",
        turn_state_override: None,
        promote_committed_profile: true,
    })
    .expect("live websocket frame sequence should complete");

    assert!(matches!(attempt, RuntimeWebsocketAttempt::Delivered));
    assert!(
        websocket_session.can_reuse("main", None),
        "successful response.completed should keep the upstream session reusable"
    );
    let tungstenite::stream::MaybeTlsStream::Plain(stream) = client_socket.get_mut() else {
        panic!("local fixture must use a plain TCP stream");
    };
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("client completion wait should be bounded");
    let mut frames = Vec::new();
    let mut control_frames = 0;
    for _ in 0..16 {
        match client_socket
            .read()
            .expect("client should receive a complete response")
        {
            WsMessage::Text(text) => frames.push(text.to_string()),
            WsMessage::Ping(_) | WsMessage::Pong(_) => control_frames += 1,
            other => panic!("unexpected downstream frame before completion: {other:?}"),
        }
        if frames.len() == 4 {
            break;
        }
    }
    assert!(
        control_frames > 0,
        "fixture must exercise a real control-frame interleaving"
    );
    assert_eq!(
        frames.len(),
        4,
        "all four ordered application frames must arrive"
    );
    assert_eq!(frames[0], "", "empty frame should stay forward-only");
    assert!(frames[1].contains("response.created"));
    assert!(frames[2].contains("response.output_text.delta"));
    assert!(frames[3].contains("response.completed"));

    let log = read_websocket_test_log_after_marker(
        &shared.log_path,
        "request=903 transport=websocket committed profile=main",
    );
    assert_eq!(
        log.matches("request=903 transport=websocket committed profile=main")
            .count(),
        1,
        "the first meaningful output must commit exactly once: {log}"
    );

    release_upstream
        .send(())
        .expect("mock upstream must remain alive until completion is observed");
    upstream
        .join()
        .expect("upstream websocket thread should finish");
    let _ = client_socket.close(None);
    let _ = std::fs::remove_file(&shared.log_path);
}

#[test]
fn websocket_presidio_fail_open_preserves_text_when_local_inspection_hits_limits() {
    let mut shared = websocket_test_shared("presidio-local-limit-fail-open");
    shared.async_runtime = Arc::new(
        TokioRuntimeBuilder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("async test runtime"),
    );
    let unavailable_addr = websocket_unused_local_addr();
    crate::runtime_proxy::register_runtime_presidio_redaction_proxy_state(
        &shared.log_path,
        Some(crate::RuntimePresidioRedactionConfig {
            analyzer_url: format!("http://{unavailable_addr}/analyze"),
            anonymizer_url: format!("http://{unavailable_addr}/anonymize"),
            languages: vec!["en".to_string()],
            language_mode: crate::PresidioLanguageMode::Fixed,
            fail_closed: false,
            trusted_hosts: Vec::new(),
            timeout_ms: 1_000,
            max_response_bytes: 1_024,
            max_concurrency: 1,
        }),
    )
    .expect("Presidio state should register");

    let mut deep_input = serde_json::json!("safe input");
    for _ in 0..40 {
        deep_input = serde_json::json!({"input": deep_input});
    }
    let text = serde_json::json!({
        "type": "response.create",
        "input": deep_input,
    })
    .to_string();

    let inspected = crate::runtime_proxy::apply_runtime_presidio_redaction_to_websocket_text(
        1, &text, &shared, false, None,
    )
    .expect("fail-open WebSocket inspection should preserve the request");

    assert_eq!(inspected.text.as_ref(), text);
    let log = read_websocket_test_log_after_marker(&shared.log_path, "presidio_redaction_error");
    assert!(log.contains("fail_mode=open"));
    crate::runtime_proxy::unregister_runtime_presidio_redaction_proxy_state(&shared.log_path);
}

#[test]
fn websocket_runtime_log_emits_only_completed_stream_payloads() {
    let _guard = acquire_test_runtime_lock();
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .expect("upstream websocket listener should bind");
    let upstream_addr = listener
        .local_addr()
        .expect("upstream websocket listener should expose address");
    let upstream = thread::spawn(move || {
        let (stream, _) = listener
            .accept()
            .expect("upstream websocket should accept connection");
        let mut socket = tungstenite::accept(stream).expect("upstream websocket handshake");
        let _request = socket
            .read()
            .expect("upstream websocket should receive request");
        for payload in [
            r#"{"type":"response.output_item.added","item":{"type":"function_call","call_id":"call-1","name":"exec"}}"#,
            r#"{"type":"response.function_call_arguments.delta","call_id":"call-1","delta":"const r = await "}"#,
            r#"{"type":"response.function_call_arguments.delta","call_id":"call-1","delta":"tools.web__run({}); text(r);"}"#,
            r#"{"type":"response.function_call_arguments.done","call_id":"call-1","arguments":"const r = await tools.web__run({}); text(r);"}"#,
            r#"{"type":"response.output_item.done","item":{"type":"function_call","call_id":"call-1","name":"exec","arguments":"const r = await tools.web__run({}); text(r);"}}"#,
            r#"{"type":"response.output_text.delta","delta":"do"}"#,
            r#"{"type":"response.output_text.delta","delta":"ne"}"#,
            r#"{"type":"response.output_text.done","text":"done"}"#,
            r#"{"type":"response.output_item.done","item":{"type":"message","role":"assistant","id":"msg-1","content":[{"type":"output_text","text":"done"}]}}"#,
            r#"{"type":"response.completed","response":{"id":"resp-1"}}"#,
        ] {
            socket
                .send(WsMessage::Text(payload.into()))
                .expect("upstream websocket should send response frame");
        }
    });

    let shared = websocket_test_shared_with_main_profile("stream-payload", upstream_addr);
    let (mut local_socket, mut client_socket) = websocket_test_local_pair();
    let handshake_request = RuntimeProxyRequest {
        method: "GET".to_string(),
        path_and_query: "/backend-api/prodex/responses".to_string(),
        headers: Vec::new(),
        body: Vec::new(),
    };
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let attempt = attempt_runtime_websocket_request(RuntimeWebsocketAttemptRequest {
        request_id: 901,
        local_socket: &mut local_socket,
        handshake_request: &handshake_request,
        request_text: r#"{"type":"response.create"}"#,
        request_previous_response_id: None,
        request_prompt_cache_key: None,
        request_session_id: None,
        request_turn_state: None,
        shared: &shared,
        websocket_session: &mut websocket_session,
        profile_name: "main",
        turn_state_override: None,
        promote_committed_profile: true,
    })
    .expect("websocket response should complete");

    assert!(matches!(attempt, RuntimeWebsocketAttempt::Delivered));
    let log = read_websocket_test_log_after_marker(&shared.log_path, "terminal_event");
    let stream_payload_count = log
        .lines()
        .filter(|line| line.contains("] stream_payload request=901"))
        .count();
    assert_eq!(stream_payload_count, 2, "{log}");
    assert!(
        log.contains(
            "source=tool-call:exec stream=\"const r = await tools.web__run({}); text(r);\""
        ) && log.contains("source=assistant stream=done")
    );
    upstream
        .join()
        .expect("upstream websocket thread should finish");
    let _ = client_socket.close(None);
    let _ = std::fs::remove_file(&shared.log_path);
}

#[test]
fn websocket_tool_call_first_completion_usage_reports_generation_timing() {
    let _guard = acquire_test_runtime_lock();
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .expect("upstream websocket listener should bind");
    let upstream_addr = listener
        .local_addr()
        .expect("upstream websocket listener should expose address");
    let upstream = thread::spawn(move || {
        let (stream, _) = listener
            .accept()
            .expect("upstream websocket should accept connection");
        let mut socket = tungstenite::accept(stream).expect("upstream websocket handshake");
        let _request = socket
            .read()
            .expect("upstream websocket should receive request");
        socket
            .send(WsMessage::Text(
                r#"{"type":"response.output_item.added","item":{"type":"function_call","call_id":"call-1","name":"exec"}}"#
                    .into(),
            ))
            .expect("upstream should send the tool item");
        thread::sleep(Duration::from_millis(10));
        socket
            .send(WsMessage::Text(
                r#"{"type":"response.function_call_arguments.delta","call_id":"call-1","delta":"{}"}"#
                    .into(),
            ))
            .expect("upstream should send the tool delta");
        socket
            .send(WsMessage::Text(
                r#"{"type":"response.completed","response":{"id":"resp-ws-throughput","usage":{"input_tokens":2,"output_tokens":8}}}"#
                    .into(),
            ))
            .expect("upstream should send completion usage");
    });

    let shared = websocket_test_shared_with_main_profile("throughput", upstream_addr);
    let (mut local_socket, mut client_socket) = websocket_test_local_pair();
    let handshake_request = RuntimeProxyRequest {
        method: "GET".to_string(),
        path_and_query: "/backend-api/prodex/responses".to_string(),
        headers: Vec::new(),
        body: Vec::new(),
    };
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let attempt = attempt_runtime_websocket_request(RuntimeWebsocketAttemptRequest {
        request_id: 902,
        local_socket: &mut local_socket,
        handshake_request: &handshake_request,
        request_text: r#"{"type":"response.create"}"#,
        request_previous_response_id: None,
        request_prompt_cache_key: None,
        request_session_id: None,
        request_turn_state: None,
        shared: &shared,
        websocket_session: &mut websocket_session,
        profile_name: "main",
        turn_state_override: None,
        promote_committed_profile: true,
    })
    .expect("websocket response should complete");

    assert!(matches!(attempt, RuntimeWebsocketAttempt::Delivered));
    for _ in 0..3 {
        client_socket
            .read()
            .expect("client should receive every tool response frame");
    }
    let log = read_websocket_test_log_after_marker(&shared.log_path, "token_usage request=902");
    let line = log
        .lines()
        .find(|line| line.contains("] token_usage request=902"))
        .expect("websocket completion usage should be logged");
    let generation_ms = line
        .split_whitespace()
        .find_map(|field| field.strip_prefix("generation_ms="))
        .and_then(|value| value.parse::<u64>().ok());
    assert!(generation_ms.is_some_and(|value| value > 0), "{line}");
    assert!(line.contains("output_tokens=8"));
    let output_tokens_per_second = line
        .split_whitespace()
        .find_map(|field| field.strip_prefix("output_tokens_per_second="))
        .and_then(|value| value.parse::<f64>().ok());
    assert!(
        output_tokens_per_second.is_some_and(|value| value > 0.0),
        "{line}"
    );
    assert!(!log.contains("token_usage_progress request=902"));
    upstream
        .join()
        .expect("upstream websocket thread should finish");
    let _ = client_socket.close(None);
    let _ = std::fs::remove_file(&shared.log_path);
}
