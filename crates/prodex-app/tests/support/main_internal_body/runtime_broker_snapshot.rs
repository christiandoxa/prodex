use super::*;

#[test]
fn runtime_proxy_broker_live_log_snapshot_is_authenticated_and_bounded() {
    const SNAPSHOT_LIMIT: usize = 8;

    let _runtime_lock = acquire_test_runtime_lock();
    let backend = RuntimeProxyBackend::start();
    let temp_dir = TestDir::isolated();
    let log_dir = temp_dir.path.join("logs");
    let _logs = TestEnvVarGuard::set("PRODEX_RUNTIME_LOG_DIR", &log_dir.to_string_lossy());
    let main_home = temp_dir.path.join("homes/main");
    write_auth_json(&main_home.join("auth.json"), "main-account");
    let state = AppState {
        active_profile: Some("main".to_string()),
        profiles: BTreeMap::from([(
            "main".to_string(),
            ProfileEntry {
                codex_home: main_home,
                managed: true,
                email: Some("main@example.com".to_string()),
                provider: ProfileProvider::Openai,
            },
        )]),
        last_run_selected_at: BTreeMap::new(),
        response_profile_bindings: BTreeMap::new(),
        session_profile_bindings: BTreeMap::new(),
    };
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let proxy = start_runtime_rotation_proxy(&paths, &state, "main", backend.base_url(), false)
        .expect("runtime proxy should start");
    assert_eq!(proxy.log_path.parent(), Some(log_dir.as_path()));
    register_runtime_broker_metadata(
        &proxy.log_path,
        RuntimeBrokerMetadata {
            broker_key: runtime_broker_key_with_smart_context(
                &backend.base_url(),
                false,
                false,
                false,
                None,
                &proxy.runtime_config.upstream_transport_identity,
            ),
            listen_addr: proxy.listen_addr.to_string(),
            started_at: Local::now().timestamp(),
            current_profile: "main".to_string(),
            include_code_review: false,
            upstream_no_proxy: false,
            instance_id: "live-log-instance".to_string(),
            admin_token: runtime_broker_test_secret("secret"),
            prodex_version: Some(runtime_current_prodex_version().to_string()),
            executable_path: None,
            executable_sha256: None,
        },
    );
    let baseline_cursor = runtime_proxy_live_log_snapshot(&proxy.log_path, 0, 0)
        .expect("live log baseline should exist")
        .cursor;
    // Queued startup logs can fill a page before the marker becomes visible.
    for index in 0..SNAPSHOT_LIMIT {
        runtime_proxy_log_to_path(
            &proxy.log_path,
            &format!("live_log_snapshot_prefix index={index}"),
        );
    }
    runtime_proxy_log_to_path(&proxy.log_path, "live_log_snapshot_test event=visible");
    runtime_proxy_flush_logs_for_path(&proxy.log_path).expect("live log should flush");
    let max_pages = runtime_log::DEFAULT_RUNTIME_LIVE_LOG_MAX_ENTRIES.div_ceil(SNAPSHOT_LIMIT);
    let mut cursor = baseline_cursor;
    let mut live_entries = Vec::new();
    for _ in 0..max_pages {
        let snapshot = runtime_proxy_live_log_snapshot(&proxy.log_path, cursor, SNAPSHOT_LIMIT)
            .expect("live log should exist");
        assert!(
            !snapshot.entries.is_empty(),
            "flushed marker should be reachable"
        );
        assert!(snapshot.entries.len() <= SNAPSHOT_LIMIT);
        for entry in &snapshot.entries {
            assert!(
                entry.sequence > cursor,
                "live entries must advance in order"
            );
            cursor = entry.sequence;
        }
        assert_eq!(snapshot.cursor, cursor);
        let found_marker = snapshot
            .entries
            .iter()
            .any(|entry| entry.line.contains("live_log_snapshot_test"));
        live_entries.extend(snapshot.entries);
        if found_marker {
            break;
        }
    }
    let marker_index = live_entries
        .iter()
        .position(|entry| entry.line.contains("live_log_snapshot_test"))
        .expect("marker should be reachable within the live-log retention bound");
    assert!(
        marker_index >= SNAPSHOT_LIMIT,
        "fixture must span multiple pages"
    );
    live_entries.truncate(marker_index + 1);

    let client = Client::builder().no_proxy().build().expect("client");
    let unauthorized = client
        .get(format!(
            "http://{}/__prodex/runtime/log/snapshot",
            proxy.listen_addr
        ))
        .send()
        .expect("unauthorized snapshot request should complete");
    assert_eq!(unauthorized.status().as_u16(), 403);

    for (query, expected_message) in [
        ("after=nope", "runtime log snapshot cursor is invalid"),
        (
            "limit=0",
            "runtime log snapshot limit is outside the supported bound",
        ),
    ] {
        let response = client
            .get(format!(
                "http://{}/__prodex/runtime/log/snapshot?{query}",
                proxy.listen_addr
            ))
            .header("X-Prodex-Admin-Token", "secret")
            .send()
            .unwrap();
        assert_eq!(response.status().as_u16(), 400);
        let body: serde_json::Value = response.json().unwrap();
        assert_eq!(body["error"]["code"], "invalid_request");
        assert_eq!(body["error"]["message"], expected_message);
    }

    let mut cursor = baseline_cursor;
    let mut http_entries = Vec::new();
    for _ in 0..max_pages {
        let response = client
            .get(format!(
                "http://{}/__prodex/runtime/log/snapshot?after={cursor}&limit={SNAPSHOT_LIMIT}",
                proxy.listen_addr,
            ))
            .header("X-Prodex-Admin-Token", "secret")
            .send()
            .expect("authorized snapshot request should complete");
        assert_eq!(response.status().as_u16(), 200);
        let body = response
            .json::<serde_json::Value>()
            .expect("snapshot should be JSON");
        let entries = body["entries"].as_array().expect("snapshot entries");
        assert!(!entries.is_empty(), "flushed marker should be reachable");
        assert!(entries.len() <= SNAPSHOT_LIMIT);
        for entry in entries {
            let sequence = entry["sequence"].as_u64().expect("entry sequence");
            assert!(sequence > cursor, "HTTP entries must advance in order");
            cursor = sequence;
        }
        assert_eq!(body["cursor"].as_u64(), Some(cursor));
        let found_marker = entries.iter().any(|entry| {
            entry["line"]
                .as_str()
                .is_some_and(|line| line.contains("live_log_snapshot_test"))
        });
        http_entries.extend(entries.iter().cloned());
        if found_marker {
            break;
        }
    }
    let marker_index = http_entries
        .iter()
        .position(|entry| {
            entry["line"]
                .as_str()
                .is_some_and(|line| line.contains("live_log_snapshot_test"))
        })
        .expect("HTTP marker should be reachable within the live-log retention bound");
    assert!(
        marker_index >= SNAPSHOT_LIMIT,
        "fixture must span multiple pages"
    );
    http_entries.truncate(marker_index + 1);
    let expected_entries = live_entries
        .iter()
        .map(|entry| {
            serde_json::json!({
                "sequence": entry.sequence,
                "line": entry.line,
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(http_entries, expected_entries);
}
