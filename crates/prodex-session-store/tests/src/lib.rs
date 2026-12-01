use super::*;
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

mod large_files;
mod provider_identity;
mod repair;
mod resume_metadata;
mod session_root;
mod state_db;
mod state_db_targeted;

fn assert_codex_session_meta_line(
    line: &str,
    session_id: &str,
    expected_timestamp: Option<&str>,
) -> serde_json::Value {
    let value: serde_json::Value =
        serde_json::from_str(line).expect("synthetic metadata should be valid JSON");
    assert_eq!(value["type"], "session_meta");
    assert_eq!(value["payload"]["session_id"], session_id);
    assert_eq!(value["payload"]["id"], session_id);
    let outer_timestamp = value["timestamp"]
        .as_str()
        .expect("synthetic metadata should include rollout timestamp");
    let payload_timestamp = value["payload"]["timestamp"]
        .as_str()
        .expect("synthetic metadata should include session timestamp");
    assert_eq!(outer_timestamp, payload_timestamp);
    if let Some(expected_timestamp) = expected_timestamp {
        assert_eq!(outer_timestamp, expected_timestamp);
    }
    assert_eq!(value["payload"]["originator"], "prodex-repair");
    assert_eq!(value["payload"]["cli_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(value["payload"]["source"], "cli");
    let cwd = value["payload"]["cwd"]
        .as_str()
        .expect("synthetic metadata should include cwd");
    let _: PathBuf = serde_json::from_value(value["payload"]["cwd"].clone())
        .expect("synthetic cwd should deserialize as a Codex PathBuf");
    assert!(!cwd.is_empty());
    value
}

#[test]
fn recent_session_workspaces_skip_invalid_and_relative_cwds() {
    let root = test_temp_dir("recent-session-workspaces");
    let sessions = root.join("sessions/2026/09/28");
    let workspace_a = root.join("workspace-a");
    let workspace_b = root.join("workspace-b");
    fs::create_dir_all(&sessions).expect("session dir should be created");
    fs::create_dir_all(&workspace_a).expect("workspace A should be created");
    fs::create_dir_all(&workspace_b).expect("workspace B should be created");

    let write_session = |name: &str, id: &str, cwd: &Path| {
        fs::write(
            sessions.join(name),
            serde_json::json!({
                "timestamp": "2026-09-28T12:00:00Z",
                "type": "session_meta",
                "payload": {
                    "id": id,
                    "cwd": cwd,
                    "originator": "codex-tui",
                    "cli_version": "0.157.0"
                }
            })
            .to_string()
                + "\n"
                + &serde_json::json!({
                    "type": "turn_context",
                    "payload": {
                        "cwd": "/should/not/be/scanned",
                        "model": "gpt-5.6"
                    }
                })
                .to_string()
                + "\n",
        )
        .expect("session should be written");
    };

    write_session(
        "rollout-a.jsonl",
        "01900000-0000-7000-8000-000000000301",
        &workspace_a,
    );
    write_session(
        "rollout-a-duplicate.jsonl",
        "01900000-0000-7000-8000-000000000302",
        &workspace_a,
    );
    write_session(
        "rollout-b.jsonl",
        "01900000-0000-7000-8000-000000000303",
        &workspace_b,
    );
    fs::write(
        sessions.join("rollout-relative.jsonl"),
        serde_json::json!({
            "timestamp": "2026-09-28T12:00:00Z",
            "type": "session_meta",
            "payload": {
                "id": "01900000-0000-7000-8000-000000000304",
                "cwd": "relative/workspace"
            }
        })
        .to_string()
            + "\n",
    )
    .expect("relative session should be written");
    fs::write(sessions.join("broken.jsonl"), "{not-json}\n")
        .expect("broken session should be written");

    let mut workspaces =
        collect_recent_session_workspaces(&root, 16).expect("workspace scan should succeed");
    workspaces.sort();
    assert_eq!(workspaces, vec![workspace_a, workspace_b]);
    assert_eq!(
        collect_recent_session_workspaces(&root, 1)
            .expect("limited workspace scan should succeed")
            .len(),
        1
    );
    assert!(
        collect_recent_session_workspaces(&root, 0)
            .expect("zero-limit scan should succeed")
            .is_empty()
    );

    let _ = fs::remove_dir_all(root);
}

#[test]
fn session_current_filters_by_cwd() {
    let root = test_temp_dir("session-current");
    let sessions = root.join("sessions");
    let current = root.join("current");
    let other = root.join("other");
    fs::create_dir_all(&sessions).expect("session dir should be created");
    fs::create_dir_all(&current).expect("current dir should be created");
    fs::create_dir_all(&other).expect("other dir should be created");
    fs::write(
        sessions.join("current.jsonl"),
        serde_json::json!({
            "timestamp": "2026-04-29T12:00:00Z",
            "payload": { "id": "current", "cwd": current.as_path() }
        })
        .to_string()
            + "\n",
    )
    .expect("current session should be written");
    fs::write(
        sessions.join("other.jsonl"),
        serde_json::json!({
            "timestamp": "2026-04-29T12:00:00Z",
            "payload": { "id": "other", "cwd": other.as_path() }
        })
        .to_string()
            + "\n",
    )
    .expect("other session should be written");

    let reports = collect_session_reports(&root, Some(&current), &AppState::default())
        .expect("sessions collect");

    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].id, "current");

    let _ = fs::remove_dir_all(root);
}

#[test]
fn session_reports_exclude_subagents_by_default() {
    let root = test_temp_dir("session-subagents");
    let sessions = root.join("sessions");
    fs::create_dir_all(&sessions).expect("session dir should be created");
    fs::write(
        sessions.join("parent.jsonl"),
        "{\"timestamp\":\"2026-04-29T12:00:00Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"parent\",\"cwd\":\"/tmp/workspace\"}}\n",
    )
    .expect("parent session should be written");
    fs::write(
        sessions.join("child.jsonl"),
        "{\"timestamp\":\"2026-04-29T12:01:00Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"child\",\"cwd\":\"/tmp/workspace\",\"source\":{\"subagent\":{\"thread_spawn\":{\"parent_thread_id\":\"parent\"}}}}}\n",
    )
    .expect("child session should be written");

    let reports =
        collect_session_reports(&root, None, &AppState::default()).expect("sessions collect");
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].id, "parent");

    let reports = collect_session_reports_with_filter(
        &root,
        SessionReportFilter {
            include_subagents: true,
            ..SessionReportFilter::default()
        },
        &AppState::default(),
    )
    .expect("sessions collect");
    assert_eq!(reports.len(), 2);
    assert!(reports.iter().any(|report| report.id == "child"));
    assert_eq!(
        reports
            .iter()
            .find(|report| report.id == "child")
            .and_then(|report| report.parent_thread_id.as_deref()),
        Some("parent")
    );

    let _ = fs::remove_dir_all(root);
}

#[test]
fn session_reports_attach_profile_bindings() {
    let root = test_temp_dir("session-profile");
    let sessions = root.join("sessions");
    fs::create_dir_all(&sessions).expect("session dir should be created");
    fs::write(
        sessions.join("bound.jsonl"),
        "{\"timestamp\":\"2026-04-29T12:00:00Z\",\"payload\":{\"id\":\"bound\"}}\n",
    )
    .expect("session should be written");
    let state = AppState {
        session_profile_bindings: BTreeMap::from([(
            "bound".to_string(),
            prodex_state::ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: 1,
            },
        )]),
        ..AppState::default()
    };

    let reports = collect_session_reports(&root, None, &state).expect("sessions collect");

    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].profile.as_deref(), Some("main"));

    let _ = fs::remove_dir_all(root);
}

#[test]
fn session_filter_mojo_preserves_exact_profile_and_blank_query_semantics() {
    let mut report =
        SessionReport::from_path(Path::new("/home/test-user/rollout-example.jsonl"), 1);
    report.id = "id-α".to_owned();
    report.thread_name = Some("İstanbul Trİage".to_owned());
    report.set_profile(Some("Main".to_owned()));

    let matches = |profile, query| {
        session_report_matches_filter(
            &report,
            &SessionReportFilter {
                profile,
                query,
                ..SessionReportFilter::default()
            },
        )
    };
    assert!(matches(None, None));
    assert!(matches(Some("Main"), Some("  ")));
    assert!(!matches(Some("main"), None));
    assert!(matches(None, Some("İSTANBUL")));
    assert!(matches(None, Some("  İSTANBUL  ")));
    assert!(!matches(None, Some("nonmatching search")));
    assert!(!matches(Some("unknown"), Some("istanbul")));
    assert!(!session_report_matches_filter(
        &report,
        &SessionReportFilter {
            current_dir: Some(Path::new("/home/test-user/other")),
            ..SessionReportFilter::default()
        }
    ));
}

#[test]
fn session_reports_filter_by_profile_and_query() {
    let root = test_temp_dir("session-filter");
    let sessions = root.join("sessions");
    let alpha_cwd = root.join("WorkspaceAlpha");
    let beta_cwd = root.join("WorkspaceBeta");
    fs::create_dir_all(&sessions).expect("session dir should be created");
    fs::create_dir_all(&alpha_cwd).expect("alpha cwd should be created");
    fs::create_dir_all(&beta_cwd).expect("beta cwd should be created");
    fs::write(
        sessions.join("alpha-special-path.jsonl"),
        serde_json::json!({
            "timestamp": "2026-04-29T12:00:00Z",
            "payload": {
                "id": "alpha-session",
                "thread_name": "Issue Triage",
                "cwd": alpha_cwd.as_path()
            }
        })
        .to_string()
            + "\n",
    )
    .expect("alpha session should be written");
    fs::write(
        sessions.join("beta-special-path.jsonl"),
        serde_json::json!({
            "timestamp": "2026-04-29T12:00:00Z",
            "payload": {
                "id": "beta-session",
                "thread_name": "Docs Review",
                "cwd": beta_cwd.as_path()
            }
        })
        .to_string()
            + "\n",
    )
    .expect("beta session should be written");
    let state = AppState {
        session_profile_bindings: BTreeMap::from([
            (
                "alpha-session".to_string(),
                prodex_state::ResponseProfileBinding {
                    binding_identity: None,
                    profile_name: "main".to_string(),
                    bound_at: 1,
                },
            ),
            (
                "beta-session".to_string(),
                prodex_state::ResponseProfileBinding {
                    binding_identity: None,
                    profile_name: "alt".to_string(),
                    bound_at: 1,
                },
            ),
        ]),
        ..AppState::default()
    };

    let profile_reports = collect_session_reports_with_filter(
        &root,
        SessionReportFilter {
            current_dir: None,
            profile: Some("main"),
            query: Some("triage"),
            include_subagents: false,
        },
        &state,
    )
    .expect("sessions collect");
    assert_eq!(profile_reports.len(), 1);
    assert_eq!(profile_reports[0].id, "alpha-session");

    let cwd_reports = collect_session_reports_with_filter(
        &root,
        SessionReportFilter {
            current_dir: None,
            profile: None,
            query: Some("workspacebeta"),
            include_subagents: false,
        },
        &state,
    )
    .expect("sessions collect");
    assert_eq!(cwd_reports.len(), 1);
    assert_eq!(cwd_reports[0].id, "beta-session");

    let path_reports = collect_session_reports_with_filter(
        &root,
        SessionReportFilter {
            current_dir: None,
            profile: None,
            query: Some("ALPHA-SPECIAL-PATH"),
            include_subagents: false,
        },
        &state,
    )
    .expect("sessions collect");
    assert_eq!(path_reports.len(), 1);
    assert_eq!(path_reports[0].id, "alpha-session");

    let profile_query_reports = collect_session_reports_with_filter(
        &root,
        SessionReportFilter {
            current_dir: None,
            profile: None,
            query: Some("ALT"),
            include_subagents: false,
        },
        &state,
    )
    .expect("sessions collect");
    assert_eq!(profile_query_reports.len(), 1);
    assert_eq!(profile_query_reports[0].id, "beta-session");

    let _ = fs::remove_dir_all(root);
}

#[test]
fn session_report_query_preserves_unicode_lowercase_semantics() {
    let mut report = SessionReport::from_path(
        Path::new("/home/test-user/.codex/sessions/unicode.jsonl"),
        0,
    );
    report.thread_name = Some("Straße İstanbul".to_string());

    assert!(session_report_matches_query(&report, "STRAẞE"));
    assert!(session_report_matches_query(&report, "İSTANBUL"));
    assert!(!session_report_matches_query(&report, "strasse"));
    assert!(session_report_matches_query(&report, ""));
    let query = "\u{2003}STRAẞE\u{3000}";
    assert!(!session_report_matches_query(&report, query));
    assert!(session_report_matches_filter(
        &report,
        &SessionReportFilter {
            query: Some(query),
            ..SessionReportFilter::default()
        }
    ));

    report.thread_name = Some("İ".repeat(1_048_576 / 3 + 1));
    assert!(!session_report_matches_filter(
        &report,
        &SessionReportFilter {
            query: Some(""),
            ..SessionReportFilter::default()
        }
    ));
    assert!(session_report_matches_filter(
        &report,
        &SessionReportFilter::default()
    ));
}

#[test]
fn session_resolver_handles_unique_ambiguous_and_missing_ids() {
    let root = test_temp_dir("session-resolve");
    let sessions = root.join("sessions");
    fs::create_dir_all(&sessions).expect("session dir should be created");
    let first_id = "11111111-1111-1111-1111-111111111111";
    let second_id = "11111111-1111-1111-1111-222222222222";
    fs::write(
        sessions.join("first.jsonl"),
        format!(
            "{{\"timestamp\":\"2026-04-29T12:00:00Z\",\"payload\":{{\"id\":\"{first_id}\"}}}}\n"
        ),
    )
    .expect("first session should be written");
    fs::write(
        sessions.join("second.jsonl"),
        format!(
            "{{\"timestamp\":\"2026-04-29T12:00:00Z\",\"payload\":{{\"id\":\"{second_id}\"}}}}\n"
        ),
    )
    .expect("second session should be written");

    let reports =
        collect_session_reports(&root, None, &AppState::default()).expect("sessions collect");
    let ids = reports
        .iter()
        .map(|report| report.id.as_str())
        .collect::<Vec<_>>();
    let plan = prodex_mojo_core::json::session_selector_match_plan(&ids, "11111111")
        .expect("session selector planner should be available");
    assert!(plan.0.is_empty());
    assert_eq!(plan.1, [0, 1]);
    let changed_plan = prodex_mojo_core::json::session_selector_match_plan(&ids, "11111112")
        .expect("session selector planner should remain sensitive");
    assert!(changed_plan.1.is_empty());
    assert_eq!(
        resolve_session_report_by_id(&reports, &first_id.to_uppercase())
            .expect("exact match should resolve")
            .id,
        first_id
    );
    assert_eq!(
        resolve_session_report_by_id(&reports, "11111111-1111-1111-1111-222")
            .expect("unique prefix should resolve")
            .id,
        second_id
    );
    assert!(matches!(
        resolve_session_report_by_id(&reports, "11111111").unwrap_err(),
        SessionResolveError::Ambiguous { .. }
    ));
    assert!(matches!(
        resolve_session_report_by_id(&reports, "99999999").unwrap_err(),
        SessionResolveError::Missing { .. }
    ));
    assert!(matches!(
        resolve_session_report_by_id(&reports, "\u{3000}11111111\u{00a0}").unwrap_err(),
        SessionResolveError::Ambiguous { .. }
    ));

    let _ = fs::remove_dir_all(root);
}

#[test]
fn session_resolver_prefers_exact_legacy_ids_over_longer_prefix_matches() {
    let exact = SessionReport::from_path(Path::new("legacy-session.jsonl"), 0);
    let reports = [
        SessionReport::from_path(Path::new("legacy-session-longer.jsonl"), 0),
        exact.clone(),
        exact,
    ];

    assert_eq!(
        resolve_session_report_by_id(&reports[..2], "legacy-session"),
        Ok(&reports[1])
    );
    assert_eq!(
        resolve_session_report_by_id(&reports, "legacy-session"),
        Err(SessionResolveError::Ambiguous {
            selector: "legacy-session".to_owned(),
            matches: vec!["legacy-session".to_owned(); 2],
        })
    );
}

#[test]
fn session_resolve_error_response_is_stable_and_redacted() {
    let missing = SessionResolveError::Missing {
        selector: "99999999-secret-selector".to_string(),
    };
    let missing_response = plan_session_resolve_error_response(&missing);
    assert_eq!(missing_response.status, SessionResolveErrorStatus::NotFound);
    assert_eq!(missing_response.code, "session_not_found");
    assert_eq!(missing_response.message, "session could not be resolved");
    assert!(!missing_response.message.contains("99999999"));
    assert!(!missing_response.message.contains("secret"));
    let missing_display = missing.to_string();
    assert_eq!(missing_display, "session could not be resolved");
    assert!(!missing_display.contains("99999999"));
    assert!(!missing_display.contains("secret"));

    let ambiguous = SessionResolveError::Ambiguous {
        selector: "11111111".to_string(),
        matches: vec![
            "11111111-1111-1111-1111-111111111111".to_string(),
            "11111111-1111-1111-1111-222222222222".to_string(),
        ],
    };
    let ambiguous_response = plan_session_resolve_error_response(&ambiguous);
    assert_eq!(
        ambiguous_response.status,
        SessionResolveErrorStatus::Conflict
    );
    assert_eq!(ambiguous_response.code, "session_selector_ambiguous");
    assert_eq!(ambiguous_response.message, "session selector is ambiguous");
    assert!(!ambiguous_response.message.contains("11111111"));
    assert!(!ambiguous_response.message.contains("22222222"));
    let ambiguous_display = ambiguous.to_string();
    assert_eq!(ambiguous_display, "session selector is ambiguous");
    assert!(!ambiguous_display.contains("11111111"));
    assert!(!ambiguous_display.contains("22222222"));
}

fn test_temp_dir(name: &str) -> PathBuf {
    static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "prodex-session-store-{name}-{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed),
    ));
    fs::create_dir(&root).expect("temp dir should be created");
    root
}

fn assert_no_repair_temporary_files(directory: &Path) {
    let entries = fs::read_dir(directory).expect("session directory should read");
    assert!(
        entries.filter_map(|entry| entry.ok()).all(|entry| !entry
            .file_name()
            .to_string_lossy()
            .contains("prodex-repair-tmp")),
        "repair temporary files should be cleaned up"
    );
}
