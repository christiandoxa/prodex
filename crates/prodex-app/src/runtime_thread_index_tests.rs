use super::{
    AppPaths, ChildProcessPlan, LatestThreadIndexState, ThreadIndexScope,
    latest_thread_index_state, reconcile_protocol,
};
use std::fs;
use std::io::{self, BufRead, BufReader, Read};
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn reconciliation_scans_all_active_and_archived_pages() {
    let responses = concat!(
        "{\"id\":99,\"result\":{}}\n",
        "{\"id\":1,\"result\":{}}\n",
        "{\"method\":\"remoteControl/status/changed\",\"params\":{}}\n",
        "{\"id\":2,\"result\":{\"data\":[],\"nextCursor\":\"active-next\"}}\n",
        "{\"id\":3,\"result\":{\"data\":[],\"nextCursor\":null}}\n",
        "{\"id\":4,\"result\":{\"data\":[],\"nextCursor\":null}}\n",
    );
    let mut reader = std::io::Cursor::new(responses.as_bytes());
    let mut written = Vec::new();

    reconcile_protocol(&mut reader, &mut written, ThreadIndexScope::Full).unwrap();

    let requests = String::from_utf8(written)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(requests.len(), 5);
    assert_eq!(requests[0]["method"], "initialize");
    assert_eq!(requests[1]["method"], "initialized");
    assert_eq!(requests[2]["method"], "thread/list");
    assert_eq!(requests[2]["params"]["archived"], false);
    assert_eq!(requests[2]["params"]["cursor"], serde_json::Value::Null);
    assert_eq!(requests[2]["params"]["useStateDbOnly"], false);
    assert_eq!(
        requests[2]["params"]["modelProviders"],
        serde_json::json!([])
    );
    assert_eq!(requests[3]["params"]["cursor"], "active-next");
    assert_eq!(requests[4]["params"]["archived"], true);
}

#[test]
fn reconciliation_accepts_large_unrelated_thread_page() {
    // Codex thread/list can return large page metadata. Only the cursor
    // controls pagination; a large data payload must not fail reconciliation.
    let page = serde_json::json!({
        "id": 2,
        "result": {
            "data": [{"metadata": "x".repeat(5 * 1024 * 1024)}],
            "nextCursor": null,
        }
    });
    let responses = format!(
        "{init}\n{page}\n{archived}\n",
        init = r#"{"id":1,"result":{}}"#,
        page = page,
        archived = r#"{"id":3,"result":{"nextCursor":null}}"#,
    );
    let mut reader = std::io::Cursor::new(responses.as_bytes());
    let mut written = Vec::new();
    reconcile_protocol(&mut reader, &mut written, ThreadIndexScope::Full).unwrap();
    let requests = String::from_utf8(written).unwrap();
    assert_eq!(requests.lines().count(), 4);
    assert!(requests.contains("\"archived\":true"));
}

#[test]
fn reconciliation_stops_reading_at_the_frame_limit() {
    let frame_limit = crate::json_boundary::APP_JSON_MAX_BYTES as u64;
    let mut reader = BufReader::new(io::repeat(b' ').take(frame_limit + 2));

    let error =
        reconcile_protocol(&mut reader, &mut Vec::new(), ThreadIndexScope::Full).unwrap_err();

    assert_eq!(
        error.to_string(),
        "thread index reconciliation JSON input exceeded its size limit"
    );
    assert_eq!(reader.fill_buf().unwrap(), b" ");
}

#[test]
fn reconciliation_rejects_repeated_cursor() {
    let responses = concat!(
        "{\"id\":1,\"result\":{}}\n",
        "{\"id\":2,\"result\":{\"nextCursor\":\"same\"}}\n",
        "{\"id\":3,\"result\":{\"nextCursor\":\"\\u0073ame\"}}\n",
    );
    let mut reader = std::io::Cursor::new(responses.as_bytes());
    let mut written = Vec::new();

    let error = reconcile_protocol(&mut reader, &mut written, ThreadIndexScope::Full).unwrap_err();

    assert!(error.to_string().contains("repeated"));
}

#[test]
fn targeted_reconciliation_requests_only_the_newest_active_page() {
    let responses = concat!(
        "{\"id\":1,\"result\":{}}\n",
        "{\"id\":2,\"result\":{\"data\":[],\"nextCursor\":\"ignored\"}}\n",
    );
    let mut reader = std::io::Cursor::new(responses.as_bytes());
    let mut written = Vec::new();

    reconcile_protocol(&mut reader, &mut written, ThreadIndexScope::Latest).unwrap();

    let requests = String::from_utf8(written).unwrap();
    let mut lines = requests.lines();
    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(
        lines.next().unwrap(),
        format!(
            r#"{{"id":1,"method":"initialize","params":{{"clientInfo":{{"name":"prodex-thread-index-reconciliation","version":"{version}"}}}}}}"#,
        )
    );
    assert_eq!(lines.next(), Some(r#"{"method":"initialized"}"#));
    assert_eq!(
        lines.next(),
        Some(concat!(
            r#"{"id":2,"method":"thread/list","params":{"archived":false,"cursor":null,"limit":1,"#,
            r#""modelProviders":[],"sortKey":"updated_at","sourceKinds":[],"useStateDbOnly":false}}"#,
        )),
    );
    assert_eq!(lines.next(), None);
}

#[test]
fn latest_thread_index_state_detects_missing_and_present_rows() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "prodex-thread-index-state-{}-{stamp}",
        std::process::id()
    ));
    fs::create_dir_all(root.join("sessions")).unwrap();
    fs::create_dir_all(root.join("overlay")).unwrap();
    let session_id = "01900000-0000-7000-8000-000000000005";
    let session_file = root
        .join("sessions")
        .join(format!("rollout-{session_id}.jsonl.zst"));
    fs::write(
        &session_file,
        zstd::stream::encode_all(&b"session"[..], 3).unwrap(),
    )
    .unwrap();
    let database = root.join("state_test.sqlite");
    let connection = rusqlite::Connection::open(&database).unwrap();
    connection
        .execute(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT NOT NULL)",
            [],
        )
        .unwrap();
    drop(connection);

    let mut child = ChildProcessPlan::new("codex".into(), root.join("overlay"));
    child
        .extra_env
        .push(("CODEX_SQLITE_HOME".into(), root.clone().into_os_string()));
    assert_eq!(
        latest_thread_index_state(&child, &session_file).unwrap(),
        LatestThreadIndexState::Missing
    );
    let connection = rusqlite::Connection::open(&database).unwrap();
    connection
        .execute(
            "INSERT INTO threads (id, rollout_path) VALUES (?1, ?2)",
            rusqlite::params![session_id, "/stale/rollout.jsonl"],
        )
        .unwrap();
    assert_eq!(
        latest_thread_index_state(&child, &session_file).unwrap(),
        LatestThreadIndexState::Stale
    );
    connection
        .execute(
            "UPDATE threads SET rollout_path = ?1 WHERE id = ?2",
            rusqlite::params![
                "sessions/rollout-01900000-0000-7000-8000-000000000005.jsonl",
                session_id
            ],
        )
        .unwrap();
    assert_eq!(
        latest_thread_index_state(&child, &session_file).unwrap(),
        LatestThreadIndexState::Present
    );
    for malformed_session_file in [
        root.join("sessions")
            .join(format!("rollout-{session_id}tail.jsonl")),
        root.join("sessions")
            .join("rollout-01900000-0000-7000-8000-00000000000g.jsonl"),
        std::path::PathBuf::new(),
    ] {
        assert_eq!(
            latest_thread_index_state(&child, &malformed_session_file).unwrap(),
            LatestThreadIndexState::Unavailable
        );
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn latest_thread_index_state_rejects_overlay_path_even_when_canonical_target_matches() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "prodex-thread-index-overlay-{}-{stamp}",
        std::process::id()
    ));
    let session_id = "01900000-0000-7000-8000-000000000006";
    let session_file = root
        .join("sessions/2026/08/19")
        .join(format!("rollout-{session_id}.jsonl"));
    let overlay_file = root
        .join(".prodex-overlay-old/sessions/2026/08/19")
        .join(format!("rollout-{session_id}.jsonl"));
    fs::create_dir_all(session_file.parent().unwrap()).unwrap();
    fs::create_dir_all(overlay_file.parent().unwrap()).unwrap();
    fs::write(&session_file, b"session").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&session_file, &overlay_file).unwrap();
    #[cfg(windows)]
    fs::copy(&session_file, &overlay_file).unwrap();

    let database = root.join("state_overlay.sqlite");
    let connection = rusqlite::Connection::open(&database).unwrap();
    connection
        .execute(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT NOT NULL)",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO threads (id, rollout_path) VALUES (?1, ?2)",
            rusqlite::params![session_id, overlay_file.display().to_string()],
        )
        .unwrap();
    drop(connection);

    let mut child = ChildProcessPlan::new("codex".into(), root.join("overlay-home"));
    child
        .extra_env
        .push(("CODEX_SQLITE_HOME".into(), root.clone().into_os_string()));
    assert_eq!(
        latest_thread_index_state(&child, &session_file).unwrap(),
        LatestThreadIndexState::Stale
    );
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn targeted_reconciliation_kills_a_hanging_app_server() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    let root = std::env::temp_dir().join(format!(
        "prodex-thread-index-hang-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let script = root.join("fake-codex.sh");
    fs::write(
        &script,
        "#!/bin/sh\nread line\nprintf '%s\\n' '{\"id\":1,\"result\":{}}'\nread line\nsleep 30\n",
    )
    .unwrap();
    let mut permissions = fs::metadata(&script).unwrap().permissions();
    permissions.set_mode(0o700);
    fs::set_permissions(&script, permissions).unwrap();
    let child = ChildProcessPlan::new(script.into_os_string(), root.clone());
    let started = Instant::now();
    let result = super::reconcile_codex_thread_index(&child, ThreadIndexScope::Latest);
    assert!(result.is_err());
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn full_reconciliation_drives_a_jsonl_app_server_process() {
    use std::os::unix::fs::PermissionsExt;

    let root = std::env::temp_dir().join(format!(
        "prodex-thread-index-app-server-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let script = root.join("fake-codex.sh");
    fs::write(
        &script,
        r##"#!/bin/sh
IFS= read -r line
case "$line" in *'"method":"initialize"'*) ;; *) exit 20 ;; esac
printf '%s\n' '{"id":1,"result":{}}'
IFS= read -r line
[ "$line" = '{"method":"initialized"}' ] || exit 21
IFS= read -r line
case "$line" in *'"archived":false'*'"cursor":null'*'"limit":100'*'"useStateDbOnly":false'*) ;; *) exit 22 ;; esac
printf '%s\n' '{"id":2,"result":{"nextCursor":"page-2"}}'
IFS= read -r line
case "$line" in *'"cursor":"page-2"'*) ;; *) exit 23 ;; esac
printf '%s\n' '{"id":3,"result":{"nextCursor":null}}'
IFS= read -r line
case "$line" in *'"archived":true'*'"cursor":null'*) ;; *) exit 24 ;; esac
printf '%s\n' '{"id":4,"result":{"nextCursor":null}}'
"##,
    )
    .unwrap();
    let mut permissions = fs::metadata(&script).unwrap().permissions();
    permissions.set_mode(0o700);
    fs::set_permissions(&script, permissions).unwrap();
    let child = ChildProcessPlan::new(script.into_os_string(), root.clone());

    super::reconcile_codex_thread_index(&child, ThreadIndexScope::Full).unwrap();

    let _ = fs::remove_dir_all(root);
}

#[test]
fn thread_state_lookup_recovers_workspace_without_rollout_file() {
    let root = std::env::temp_dir().join(format!(
        "prodex-thread-state-workspace-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let workspace = root.join("workspace");
    fs::create_dir_all(&workspace).unwrap();
    let session_id = "01900000-0000-7000-8000-000000000071";
    let database = root.join("state_5.sqlite");
    let connection = rusqlite::Connection::open(&database).unwrap();
    connection
        .execute("CREATE TABLE threads (id TEXT PRIMARY KEY, cwd TEXT)", [])
        .unwrap();
    connection
        .execute(
            "INSERT INTO threads (id, cwd) VALUES (?1, ?2)",
            rusqlite::params![session_id, workspace.display().to_string()],
        )
        .unwrap();
    drop(connection);

    assert_eq!(
        super::runtime_thread_workspace_for_session(&root, session_id).as_deref(),
        Some(workspace.as_path())
    );
    assert_eq!(
        super::runtime_thread_workspace_for_session(&root, "01900000-0000-7000-8000-000000000072"),
        None
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn thread_state_lookup_remembers_latest_model_per_provider() {
    let root = std::env::temp_dir().join(format!(
        "prodex-thread-state-model-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let database = root.join("state_5.sqlite");
    let connection = rusqlite::Connection::open(&database).unwrap();
    connection
        .execute(
            "CREATE TABLE threads (
                id TEXT PRIMARY KEY,
                model_provider TEXT,
                model TEXT,
                reasoning_effort TEXT,
                updated_at_ms INTEGER
            )",
            [],
        )
        .unwrap();
    for row in [
        (
            "openai-old",
            "prodex-openai-governed-http",
            "gpt-5.6-sol",
            Some("high"),
            10_i64,
        ),
        (
            "gemini-new",
            "prodex-gemini",
            "gemini-2.5-pro",
            Some("medium"),
            30_i64,
        ),
        (
            "openai-new",
            "prodex-openai-governed-http",
            "gpt-6-luna",
            Some("max"),
            20_i64,
        ),
    ] {
        connection
            .execute(
                "INSERT INTO threads
                 (id, model_provider, model, reasoning_effort, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![row.0, row.1, row.2, row.3, row.4],
            )
            .unwrap();
    }
    drop(connection);

    assert_eq!(
        super::latest_runtime_thread_model_selection(
            &root,
            prodex_provider_core::ProviderId::OpenAi
        ),
        Some(("gpt-6-luna".to_string(), Some("max".to_string())))
    );
    assert_eq!(
        super::latest_runtime_thread_model_selection(
            &root,
            prodex_provider_core::ProviderId::Gemini
        ),
        Some(("gemini-2.5-pro".to_string(), Some("medium".to_string())))
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn reconciliation_maps_matching_errors_missing_results_and_malformed_json() {
    for (response, expected) in [
        (
            "",
            "Codex app-server stopped during thread index reconciliation",
        ),
        (
            "{\"id\":1,\"error\":{\"message\":\"denied\"}}\n",
            "Codex thread index reconciliation failed: denied",
        ),
        (
            "{\"id\":1,\"error\":{}}\n",
            "Codex thread index reconciliation failed: unknown app-server error",
        ),
        (
            "{\"id\":1}\n",
            "Codex app-server response is missing its result",
        ),
        (
            "{\"id\":1,\"result\":{}}\n{\"id\":2,\"result\":{\"nextCursor\":false}}\n",
            "Codex app-server returned an invalid thread list cursor",
        ),
        (
            "{\n",
            "Codex app-server returned invalid JSON during thread index reconciliation",
        ),
    ] {
        let mut reader = std::io::Cursor::new(response.as_bytes());
        let error =
            reconcile_protocol(&mut reader, &mut Vec::new(), ThreadIndexScope::Full).unwrap_err();
        assert_eq!(error.to_string(), expected);
        if expected.contains("invalid JSON") {
            assert!(format!("{error:#}").len() > error.to_string().len());
        }
    }
}

#[test]
fn targeted_repair_saves_unverified_indexes_and_only_clears_the_matching_marker() {
    let root = std::env::temp_dir().join(format!(
        "prodex-thread-index-repair-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let paths = AppPaths {
        root: root.join("prodex"),
        state_file: root.join("prodex/state.json"),
        managed_profiles_root: root.join("prodex/profiles"),
        shared_codex_root: root.join("shared"),
        legacy_shared_codex_root: root.join("legacy-shared"),
    };
    let session_id = "01900000-0000-7000-8000-000000000005";
    let rollout_path = format!("sessions/rollout-{session_id}.jsonl");
    let session_file = paths.shared_codex_root.join(&rollout_path);
    let other = paths.shared_codex_root.join("sessions/other.jsonl");
    let marker = paths.root.join("thread-index-dirty.json");
    let child = ChildProcessPlan::new(
        root.join("missing-codex").into_os_string(),
        paths.shared_codex_root.clone(),
    );
    fs::create_dir_all(session_file.parent().unwrap()).unwrap();
    fs::write(&session_file, b"synthetic session").unwrap();

    super::repair_latest_thread_index(&paths, &child, &session_file).unwrap();
    assert!(!marker.exists());

    fs::write(
        paths.shared_codex_root.join("state_broken.sqlite"),
        b"invalid",
    )
    .unwrap();
    super::repair_latest_thread_index(&paths, &child, &session_file).unwrap();
    assert!(super::dirty_marker_targets(&paths, &session_file).unwrap());

    let connection =
        rusqlite::Connection::open(paths.shared_codex_root.join("state_latest.sqlite")).unwrap();
    connection
        .execute(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT NOT NULL)",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO threads (id, rollout_path) VALUES (?1, 'sessions/stale.jsonl')",
            [session_id],
        )
        .unwrap();
    super::save_dirty_marker(&paths, &other).unwrap();
    super::repair_latest_thread_index(&paths, &child, &session_file).unwrap();
    assert!(super::dirty_marker_targets(&paths, &session_file).unwrap());

    connection
        .execute("UPDATE threads SET rollout_path = ?1", [&rollout_path])
        .unwrap();
    drop(connection);
    super::save_dirty_marker(&paths, &other).unwrap();
    super::repair_latest_thread_index(&paths, &child, &session_file).unwrap();
    assert!(super::dirty_marker_targets(&paths, &other).unwrap());

    super::save_dirty_marker(&paths, &session_file).unwrap();
    super::repair_latest_thread_index(&paths, &child, &session_file).unwrap();
    assert!(!marker.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn dirty_marker_preserves_wire_format_targeting_and_malformed_boundaries() {
    let root = std::env::temp_dir().join(format!(
        "prodex-thread-index-marker-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let paths = AppPaths {
        root: root.join("prodex"),
        state_file: root.join("prodex/state.json"),
        managed_profiles_root: root.join("prodex/profiles"),
        shared_codex_root: root.join("shared"),
        legacy_shared_codex_root: root.join("legacy-shared"),
    };
    let session_file = paths.shared_codex_root.join("sessions/current.jsonl");
    let other_session = paths.shared_codex_root.join("sessions/other.jsonl");
    fs::create_dir_all(session_file.parent().unwrap()).unwrap();
    fs::write(&session_file, b"current").unwrap();
    fs::write(&other_session, b"other").unwrap();

    super::save_dirty_marker(&paths, &session_file).unwrap();
    let marker_path = paths.root.join("thread-index-dirty.json");
    assert_eq!(
        fs::read(&marker_path).unwrap(),
        br#"{"schema_version":1,"rollout_path":"sessions/current.jsonl"}"#,
    );
    assert_eq!(
        super::dirty_marker_session_file(&paths, &marker_path).as_deref(),
        Some(session_file.as_path())
    );
    assert!(super::dirty_marker_targets(&paths, &session_file).unwrap());
    assert!(!super::dirty_marker_targets(&paths, &other_session).unwrap());

    fs::write(
        &marker_path,
        br#"{"rollout_path":"sessions\/curre\u006et.jsonl","ignored":true,"schema_version":1}"#,
    )
    .unwrap();
    assert_eq!(
        super::dirty_marker_session_file(&paths, &marker_path).as_deref(),
        Some(session_file.as_path())
    );
    assert!(super::dirty_marker_targets(&paths, &session_file).unwrap());

    for malformed in [
        br#"{"schema_version":2,"rollout_path":"sessions/current.jsonl"}"#.as_slice(),
        br#"{"schema_version":1.0,"rollout_path":"sessions/current.jsonl"}"#.as_slice(),
        br#"{"schema_version":1,"rollout_path":"../outside.jsonl"}"#.as_slice(),
        br#"{"schema_version":1,"schema_version":1,"rollout_path":"sessions/current.jsonl"}"#
            .as_slice(),
        br#"{"schema_version":1,"rollout_path":"wrong","rollout_path":"sessions/current.jsonl"}"#
            .as_slice(),
    ] {
        fs::write(&marker_path, malformed).unwrap();
        assert!(super::dirty_marker_session_file(&paths, &marker_path).is_none());
        assert!(!super::dirty_marker_targets(&paths, &session_file).unwrap());
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn thread_state_lookups_prefer_lexically_latest_sqlite_filename() {
    let root = std::env::temp_dir().join(format!(
        "prodex-thread-state-db-priority-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let session_id = "01900000-0000-7000-8000-000000000075";
    let winner = root.join("workspace-winner");
    let loser = root.join("workspace-loser");
    fs::create_dir_all(&winner).unwrap();
    fs::create_dir_all(&loser).unwrap();
    for (filename, cwd, model) in [
        ("state_10.sqlite", &loser, "fallback-model"),
        ("state_9.sqlite", &winner, "preferred-model"),
    ] {
        let connection = rusqlite::Connection::open(root.join(filename)).unwrap();
        connection
            .execute(
                "CREATE TABLE threads (
                    id TEXT PRIMARY KEY, cwd TEXT, model_provider TEXT, model TEXT,
                    reasoning_effort TEXT, updated_at_ms INTEGER
                )",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO threads (id, cwd, model_provider, model, updated_at_ms)
                 VALUES (?1, ?2, 'prodex-openai-governed-http', ?3, 10)",
                rusqlite::params![session_id, cwd.to_string_lossy(), model],
            )
            .unwrap();
    }
    assert_eq!(
        super::runtime_thread_workspace_for_session(&root, session_id).as_deref(),
        Some(winner.as_path()),
    );
    assert_eq!(
        super::latest_runtime_thread_model_selection(
            &root,
            prodex_provider_core::ProviderId::OpenAi,
        ),
        Some(("preferred-model".to_string(), None)),
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn thread_state_database_order_filters_out_directories_and_bad_names() {
    let root = std::env::temp_dir().join(format!(
        "prodex-thread-state-db-filter-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    for name in ["state_雪.sqlite", "state_é.sqlite", "state_a.sqlite"] {
        fs::write(root.join(name), b"invalid sqlite but valid candidate path").unwrap();
    }
    fs::write(root.join("not_state.sqlite"), b"not a candidate").unwrap();
    fs::write(root.join("state_old.sqlite.bak"), b"not a candidate").unwrap();
    fs::write(root.join("State_prefix.sqlite"), b"not a candidate").unwrap();
    fs::write(root.join("state_extension.SQLITE"), b"not a candidate").unwrap();
    fs::create_dir(root.join("state_dir.sqlite")).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("state_a.sqlite"), root.join("state_link.sqlite"))
            .unwrap();
    }
    let candidates = super::runtime_thread_state_database_paths(&root)
        .unwrap()
        .into_iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        candidates,
        ["state_雪.sqlite", "state_é.sqlite", "state_a.sqlite"],
    );
    fs::remove_dir_all(root).unwrap();
}
