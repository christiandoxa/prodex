use super::*;
use std::ffi::OsString;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_overlay(name: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    // Managed overlays use resolved directories. Normalize the OS temp root before
    // passing this fixture to the no-follow private catalog writer.
    std::env::temp_dir()
        .canonicalize()
        .expect("temporary root must exist")
        .join(format!("prodex-{name}-{}-{stamp}", std::process::id()))
}

#[test]
fn local_document_instructions_preserve_the_overlay_override() {
    let root = temp_overlay("local-documents");
    std::fs::create_dir_all(&root).unwrap();
    let agents = root.join("AGENTS.md");
    let override_agents = root.join("AGENTS.override.md");
    std::fs::write(&agents, "Base instructions.\n").unwrap();
    std::fs::write(&override_agents, "User instructions.\n").unwrap();

    write_local_document_instructions(&root).unwrap();
    write_local_document_instructions(&root).unwrap();

    let contents = std::fs::read_to_string(override_agents).unwrap();
    assert!(contents.starts_with("User instructions.\n"));
    assert_eq!(contents.matches("## Local documents").count(), 1);
    assert!(contents.contains("pdftotext"));
    assert!(contents.contains("word/document.xml"));
    assert_eq!(
        std::fs::read_to_string(agents).unwrap(),
        "Base instructions.\n"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn optional_incompatible_tool_is_informational_unless_required() {
    let invalid_rtk = prodex_optional_tools::ToolHealth {
        id: prodex_optional_tools::OptionalToolId::Rtk,
        status: prodex_optional_tools::ToolHealthStatus::Invalid,
        source: Some(prodex_optional_tools::ToolDiscoverySource::Path),
        path: Some(PathBuf::from("/home/test-user/.local/bin/rtk")),
        version: Some("0.45.0".to_string()),
        digest: None,
        can_activate: false,
        detail: "rtk 0.45.0 is too old; Prodex requires 0.46.0 or newer".to_string(),
    };
    let plan = prodex_optional_tools::ToolActivationPlan {
        activations: Vec::new(),
        unavailable: vec![invalid_rtk],
    };

    let optional_required = prodex_optional_tools::OptionalToolSet::default();
    let decision = runtime_optional_tool_decision(&plan, &optional_required).unwrap();
    assert_eq!(decision, OverlayToolPlanDecision::SkipIncompatible(1));
    let messages = optional_tool_skip_messages(&plan, &decision);
    assert_eq!(messages.len(), 1);
    assert!(messages[0].contains("rtk: skipped for this launch"));
    assert!(messages[0].contains("Update when convenient"));
    assert!(messages[0].contains("minimum supported: 0.46.0"));

    let required = [prodex_optional_tools::OptionalToolId::Rtk]
        .into_iter()
        .collect::<prodex_optional_tools::OptionalToolSet>();
    let decision = runtime_optional_tool_decision(&plan, &required).unwrap();
    assert_eq!(decision, OverlayToolPlanDecision::RequiredUnavailable(0));
    let error = required_optional_tool_error(&plan, 0);
    assert!(error.contains("required optional tool rtk is unavailable"));

    let mixed = prodex_optional_tools::ToolActivationPlan {
        activations: Vec::new(),
        unavailable: vec![
            plan.unavailable[0].clone(),
            prodex_optional_tools::ToolHealth {
                id: prodex_optional_tools::OptionalToolId::CodebaseMemoryMcp,
                status: prodex_optional_tools::ToolHealthStatus::Missing,
                source: None,
                path: None,
                version: None,
                digest: None,
                can_activate: false,
                detail: "codebase-memory-mcp was not found in managed roots or PATH".into(),
            },
        ],
    };
    let required_codebase = [prodex_optional_tools::OptionalToolId::CodebaseMemoryMcp]
        .into_iter()
        .collect::<prodex_optional_tools::OptionalToolSet>();
    let decision = runtime_optional_tool_decision(&mixed, &required_codebase).unwrap();
    assert_eq!(decision, OverlayToolPlanDecision::RequiredUnavailable(1));
    assert!(optional_tool_skip_messages(&mixed, &decision).is_empty());
}

#[test]
fn optional_tool_plan_without_unavailable_items_is_ready() {
    let plan = prodex_optional_tools::ToolActivationPlan::default();
    assert_eq!(
        runtime_optional_tool_decision(&plan, &prodex_optional_tools::OptionalToolSet::default())
            .unwrap(),
        OverlayToolPlanDecision::Ready
    );
}

#[test]
fn super_workspace_trust_is_persisted_into_overlay_config() {
    let root = temp_overlay("super-workspace-trust");
    std::fs::create_dir_all(&root).unwrap();
    let args = vec![
        OsString::from("-c"),
        OsString::from("projects={\"/tmp/super-workspace\"={trust_level=\"trusted\"}}"),
        OsString::from("resume"),
        OsString::from("01900000-0000-7000-8000-000000000777"),
    ];

    project_super_workspace_trust(&root, &args).unwrap();

    let rendered = std::fs::read_to_string(root.join("config.toml")).unwrap();
    let config: toml::Value = toml::from_str(&rendered).unwrap();
    assert_eq!(
        config["projects"]["/tmp/super-workspace"]["trust_level"].as_str(),
        Some("trusted")
    );
    assert_eq!(args[2], OsString::from("resume"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn local_super_resume_disables_implicit_daemon_reuse() {
    let mut args = vec![
        OsString::from("resume"),
        OsString::from("01900000-0000-7000-8000-000000000778"),
    ];

    ensure_local_super_uses_owned_server(true, false, &mut args);

    assert_eq!(args.first(), Some(&OsString::from("--no-daemon")));
    assert!(args.iter().any(|arg| arg == "resume"));
}

#[test]
fn local_super_private_companion_does_not_add_no_daemon() {
    let mut args = Vec::new();

    ensure_local_super_uses_owned_server(true, true, &mut args);

    assert!(!args.iter().any(|arg| arg == "--no-daemon"));
}

#[cfg(unix)]
#[test]
fn private_companion_becomes_the_tui_remote_server() {
    let mut child = prodex_runtime_launch::ChildProcessPlan::new(
        OsString::from("codex"),
        PathBuf::from("/tmp/codex-home"),
    );
    let socket = PathBuf::from("/tmp/prodex-super-private.sock");

    connect_child_to_private_companion(&mut child, &socket);

    assert_eq!(child.args.first(), Some(&OsString::from("--remote")));
    assert_eq!(
        child.args.get(1),
        Some(&OsString::from("unix:///tmp/prodex-super-private.sock"))
    );
}

#[test]
fn explicit_remote_super_transport_is_preserved() {
    let mut args = vec![
        OsString::from("--remote"),
        OsString::from("unix:///tmp/user-selected.sock"),
    ];

    ensure_local_super_uses_owned_server(true, false, &mut args);

    assert!(!args.iter().any(|arg| arg == "--no-daemon"));
}

#[test]
fn hook_trust_bypass_stays_cli_only_in_overlay_config() {
    let root = temp_overlay("hook-trust-overlay");
    std::fs::create_dir_all(&root).unwrap();
    let args = vec![
        OsString::from("--dangerously-bypass-hook-trust"),
        OsString::from("-c"),
        OsString::from("disable_paste_burst=true"),
    ];

    configure_overlay_codex_home(&root, &args, false).unwrap();

    let rendered = std::fs::read_to_string(root.join("config.toml")).unwrap();
    let config: toml::Value = toml::from_str(&rendered).unwrap();
    assert!(config.get("bypass_hook_trust").is_none());
    assert_eq!(
        config
            .get("disable_paste_burst")
            .and_then(toml::Value::as_bool),
        Some(true)
    );
    assert!(
        args.iter()
            .any(|arg| arg == "--dangerously-bypass-hook-trust")
    );

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn saved_session_marker_records_fresh_super_without_enabling_auto_rotate() {
    let root = temp_overlay("saved-session-marker");
    std::fs::create_dir_all(&root).unwrap();
    let _home = crate::TestEnvVarGuard::set("PRODEX_HOME", root.to_str().unwrap());
    let shared = root.join("shared-codex");
    let _shared = crate::TestEnvVarGuard::set("PRODEX_SHARED_CODEX_HOME", shared.to_str().unwrap());
    let paths = AppPaths::discover().unwrap();
    let command = crate::parse_cli_command_from(["prodex", "s", "--no-auto-rotate"]).unwrap();
    let crate::Commands::Super(args) = command else {
        panic!("expected Super");
    };
    let args = args.into_runtime_tool_args_with_presidio(false).unwrap();
    let mut strategy = RuntimeToolLaunchStrategy::new_with_sub_agent(args, None).unwrap();
    assert!(strategy.args.no_auto_rotate);
    assert!(strategy.goal_usage_limit_monitor.is_none());
    let marker = saved_session_marker_for_launch(&strategy, &paths, &[])
        .unwrap()
        .unwrap();
    assert_eq!(
        marker.parent(),
        Some(paths.root.join("runtime-goal-monitors").as_path())
    );
    assert!(
        !marker.exists(),
        "only the running launch's hook may report a session ID"
    );
    assert!(strategy.goal_usage_limit_monitor.is_none());
    assert!(
        saved_session_marker_for_launch(&strategy, &paths, &["exec".into(), "hi".into()])
            .unwrap()
            .is_none()
    );
    assert!(
        saved_session_marker_for_launch(
            &strategy,
            &paths,
            &["--remote".into(), "unix:///external".into()]
        )
        .unwrap()
        .is_none()
    );
    strategy.args.dry_run = true;
    assert!(
        saved_session_marker_for_launch(&strategy, &paths, &[])
            .unwrap()
            .is_none()
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn explicit_local_super_configuration_keeps_cli_precedence_in_owned_server() {
    let root = temp_overlay("local-cli-precedence");
    std::fs::create_dir_all(&root).unwrap();
    let state_home = root.join("state");
    let _home = crate::TestEnvVarGuard::set("PRODEX_HOME", state_home.to_str().unwrap());
    let shared_home = root.join("shared");
    let _shared =
        crate::TestEnvVarGuard::set("PRODEX_SHARED_CODEX_HOME", shared_home.to_str().unwrap());
    std::fs::write(
        root.join("config.toml"),
        "model=\"gpt-5.6-luna\"\nmodel_reasoning_effort=\"max\"\n",
    )
    .unwrap();
    let crate::Commands::Super(args) = crate::parse_cli_command_from([
        "prodex",
        "s",
        "--url",
        "http://127.0.0.1:8899",
        "--model",
        "offrail-27b",
        "--context-window",
        "118272",
        "--auto-compact-token-limit",
        "100000",
    ])
    .unwrap() else {
        panic!("expected Super");
    };
    let args = args.into_runtime_tool_args_with_presidio(false).unwrap();
    let strategy = RuntimeToolLaunchStrategy::new_with_sub_agent(args, None).unwrap();
    let mut runtime =
        crate::prepare_local_provider_catalog_codex_args(&root, &strategy.codex_args, None)
            .unwrap();
    project_fresh_super_config(&strategy, &root, &mut runtime).unwrap();
    let server = super::super::project_app_server_config_args(&runtime, false);
    for (key, expected) in [
        ("model", "offrail-27b"),
        ("model_provider", "prodex-local"),
        ("model_context_window", "118272"),
        ("model_auto_compact_token_limit", "100000"),
        ("model_reasoning_effort", "medium"),
    ] {
        assert_eq!(
            crate::codex_cli_config_override_value(&runtime, key).as_deref(),
            Some(expected)
        );
        assert_eq!(
            crate::codex_cli_config_override_value(&server, key).as_deref(),
            Some(expected)
        );
    }
    assert!(crate::codex_cli_config_override_value(&server, "model_catalog_json").is_some());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn disposable_overlay_preserves_native_goal_and_index_database_home() {
    let root = temp_overlay("persistent-sqlite");
    let shared = root.join("shared");
    let external = root.join("external");
    for managed in [false, true] {
        let prepared = PreparedRuntimeLaunch {
            selected_profile: None,
            paths: AppPaths {
                root: root.clone(),
                state_file: root.join("state.json"),
                managed_profiles_root: root.join("profiles"),
                shared_codex_root: shared.clone(),
                legacy_shared_codex_root: root.join("legacy"),
            },
            codex_home: external.clone(),
            managed,
            runtime_proxy: None,
        };
        let expected = if managed { &shared } else { &external };
        std::fs::create_dir_all(expected).unwrap();
        let mut child = prodex_runtime_launch::ChildProcessPlan::new(
            "codex".into(),
            root.join("temporary-overlay"),
        );
        preserve_overlay_sqlite_home(&mut child, &prepared, None);
        assert_eq!(
            child.extra_env,
            vec![(
                OsString::from("CODEX_SQLITE_HOME"),
                expected.as_os_str().to_owned()
            )]
        );
        let db = rusqlite::Connection::open(expected.join("goals_1.sqlite")).unwrap();
        db.execute_batch("CREATE TABLE IF NOT EXISTS fixture_goals (objective TEXT); INSERT INTO fixture_goals VALUES ('preserve paused goal');").unwrap();
        drop(db);
        let mut next =
            prodex_runtime_launch::ChildProcessPlan::new("codex".into(), root.join("next-overlay"));
        preserve_overlay_sqlite_home(&mut next, &prepared, Some(" ".into()));
        assert_eq!(next.extra_env, child.extra_env);
        let db =
            rusqlite::Connection::open(PathBuf::from(&next.extra_env[0].1).join("goals_1.sqlite"))
                .unwrap();
        assert_eq!(
            db.query_row("SELECT objective FROM fixture_goals LIMIT 1", [], |row| row
                .get::<_, String>(0))
                .unwrap(),
            "preserve paused goal"
        );
        drop(db);
        next.extra_env.clear();
        preserve_overlay_sqlite_home(&mut next, &prepared, Some("explicit-sqlite-home".into()));
        assert_eq!(next.extra_env[0].1, OsString::from("explicit-sqlite-home"));
        preserve_overlay_sqlite_home(&mut next, &prepared, Some("must-not-overwrite".into()));
        assert_eq!(next.extra_env.len(), 1);
        assert_eq!(next.extra_env[0].1, OsString::from("explicit-sqlite-home"));
    }
    std::fs::remove_dir_all(root).unwrap();
}
