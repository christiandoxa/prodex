use super::*;
use crate::runtime_broker_shared::RuntimeProxyEndpoint;
use crate::test_support::TestTempDir;
use crate::{
    AppState, AppStateIoExt, ProfileEntry, ProfileProvider, TestEnvVarGuard,
    codex_cli_config_override_value,
};
use prodex_cli::CodexRuntimeFeatureArgs;
use std::fs;

fn run_args(codex_args: &[&str]) -> RunArgs {
    RunArgs {
        profile: None,
        auto_rotate: false,
        no_auto_rotate: true,
        auto_redeem: false,
        skip_quota_check: true,
        full_access: false,
        base_url: None,
        no_proxy: false,
        dry_run: false,
        codex_features: CodexRuntimeFeatureArgs::default(),
        codex_args: codex_args.iter().copied().map(OsString::from).collect(),
    }
}

#[test]
fn remote_exec_route_skips_legacy_profile_v2_value_before_command() {
    let args = ["--profile-v2", "work", "exec", "--remote"].map(OsString::from);

    assert!(codex_remote_exec_requested(&args));
}

#[test]
fn command_server_route_respects_managed_stdio_and_dry_run() {
    for subcommand in ["app-server", "exec-server", "mcp-server"] {
        assert_eq!(
            run_launch_route(&run_args(&[subcommand, "--stdio"])),
            RunLaunchRoute::CodexCommandServerManagedStdio
        );
    }

    for args in [
        run_args(&["remote-control"]),
        run_args(&["exec", "--dangerously-bypass-hook-trust", "fixture"]),
        run_args(&["--dry-run", "mcp-server"]),
        RunArgs {
            dry_run: true,
            ..run_args(&["mcp-server"])
        },
    ] {
        assert_eq!(run_launch_route(&args), RunLaunchRoute::ManagedRuntime);
    }
}

#[test]
fn command_server_plan_uses_selected_home_and_projects_proxy_endpoint() {
    let temp = TestTempDir::new("command-server-profile");
    let _home = TestEnvVarGuard::set("PRODEX_HOME", &temp.path().to_string_lossy());
    let _shared = TestEnvVarGuard::set("PRODEX_SHARED_CODEX_HOME", "shared-codex");
    let _logs = TestEnvVarGuard::set(
        "PRODEX_RUNTIME_LOG_DIR",
        &temp.path().join("logs").to_string_lossy(),
    );
    let paths = AppPaths::discover().unwrap();
    AppState {
        active_profile: Some("main".to_string()),
        profiles: ["main", "second"]
            .into_iter()
            .map(|name| {
                let codex_home = temp.path().join(name);
                fs::create_dir_all(&codex_home).unwrap();
                (
                    name.to_string(),
                    ProfileEntry {
                        codex_home,
                        managed: false,
                        email: None,
                        provider: ProfileProvider::Openai,
                    },
                )
            })
            .collect(),
        ..AppState::default()
    }
    .save(&paths)
    .unwrap();

    let args = RunArgs {
        profile: Some("second".to_string()),
        ..run_args(&["app-server", "--stdio"])
    };
    let passthrough = args.codex_args.clone();
    let mut strategy = RunCommandStrategy::new(args).unwrap();
    let mut request = strategy.runtime_request();
    request.smart_context_enabled = false;
    let prepared = prepare_codex_command_server_runtime_launch(request).unwrap();
    let child = strategy.build_plan(&prepared, None).unwrap().child;
    assert_eq!(child.codex_home, temp.path().join("second"));
    assert_eq!(child.args, passthrough);

    let endpoint = RuntimeProxyEndpoint {
        listen_addr: "127.0.0.1:4455".parse().unwrap(),
        openai_mount_path: "/backend-api/prodex".to_string(),
        local_model_provider_id: None,
        force_http_responses: true,
        realtime_ws_base_url: None,
        realtime_ws_model: None,
        lease_dir: paths.root.join("leases"),
        broker_session_affinity_control: None,
        _lease: None,
        _direct_proxy: None,
    };
    let child = strategy
        .build_plan(&prepared, Some(&endpoint))
        .unwrap()
        .child;
    assert_eq!(
        codex_cli_config_override_value(&child.args, "openai_base_url").as_deref(),
        Some("http://127.0.0.1:4455/_prodex/http/backend-api/prodex")
    );
    assert_eq!(
        codex_cli_config_override_value(&child.args, "chatgpt_base_url"),
        None
    );
    assert!(child.args.ends_with(&passthrough));
}
