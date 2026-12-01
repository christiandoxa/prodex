use super::*;
use crate::{AppPaths, AppState, TestEnvVarGuard, TestTempDir};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;

fn app_paths(directory: &TestTempDir) -> AppPaths {
    let root = directory.path();
    AppPaths {
        root: root.to_path_buf(),
        state_file: root.join("state.json"),
        managed_profiles_root: root.join("profiles"),
        shared_codex_root: root.join("shared-codex"),
        legacy_shared_codex_root: root.join("legacy-shared-codex"),
    }
}

#[test]
fn runtime_tuning_snapshot_reports_effective_policy_and_env_values() {
    let _env = TestEnvVarGuard::lock();
    let directory = TestTempDir::new("prodex-runtime-tuning-smoke");
    let paths = app_paths(&directory);
    fs::write(
        paths.root.join("policy.toml"),
        r#"
version = 1

[runtime_proxy]
worker_count = 8
responses_active_limit = 9
profile_inflight_soft_limit = 7
profile_inflight_hard_limit = 11
sync_probe_pressure_pause_ms = 2
"#,
    )
    .expect("policy should be written");

    let default =
        RuntimeConfig::from_environment(&paths, RuntimeConfigEnvironment::default(), None)
            .expect("policy should load without overrides");
    assert_eq!(default.tuning.worker_count, 8);
    assert_eq!(default.tuning.profile_inflight_soft_limit, 7);
    assert_eq!(default.tuning.profile_inflight_hard_limit, 11);
    assert_eq!(default.sync_probe_pressure_pause_ms, 2);
    assert!(!default.response_chain_trace);

    let values = BTreeMap::from([
        ("PRODEX_RUNTIME_PROXY_WORKER_COUNT", "999"),
        ("PRODEX_RUNTIME_PROXY_ASYNC_WORKER_COUNT", "1"),
        ("PRODEX_RUNTIME_PROXY_PROFILE_INFLIGHT_SOFT_LIMIT", "13"),
        ("PRODEX_RUNTIME_PROXY_PROFILE_INFLIGHT_HARD_LIMIT", "17"),
        ("PRODEX_RUNTIME_PROXY_SYNC_PROBE_PRESSURE_PAUSE_MS", "1"),
        ("PRODEX_RUNTIME_RESPONSE_CHAIN_TRACE", "true"),
    ]);
    let environment =
        RuntimeConfigEnvironment::read_with(|key| values.get(key).copied().map(OsString::from));
    let config = RuntimeConfig::from_environment(&paths, environment, None)
        .expect("runtime config should load");
    let snapshot = collect_runtime_tuning_snapshot(&config);

    assert_eq!(snapshot.worker_count, 64);
    assert_eq!(snapshot.async_worker_count, 2);
    assert_eq!(snapshot.lane_limits.responses, 9);
    assert_eq!(snapshot.profile_inflight_soft_limit, 13);
    assert_eq!(snapshot.profile_inflight_hard_limit, 17);
    assert_eq!(config.sync_probe_pressure_pause_ms, 1);
    assert!(config.response_chain_trace);
}

#[test]
fn runtime_config_rejects_invalid_values_before_listener_bind() {
    let directory = TestTempDir::new("prodex-runtime-config-invalid");
    let paths = app_paths(&directory);
    let _workers = TestEnvVarGuard::set("PRODEX_RUNTIME_PROXY_WORKER_COUNT", "0");
    let _soft = TestEnvVarGuard::set("PRODEX_RUNTIME_PROXY_PROFILE_INFLIGHT_SOFT_LIMIT", "0");
    let _hard = TestEnvVarGuard::set("PRODEX_RUNTIME_PROXY_PROFILE_INFLIGHT_HARD_LIMIT", "0");
    let _body = TestEnvVarGuard::set(
        "PRODEX_RUNTIME_PROXY_MAX_REQUEST_BODY_BYTES",
        "fixture-private-value",
    );
    let log_dir = paths.root.join("logs");
    let _logs = TestEnvVarGuard::set("PRODEX_RUNTIME_LOG_DIR", log_dir.to_str().unwrap());

    let result = crate::start_runtime_rotation_proxy_with_listen_addr(
        &paths,
        &AppState::default(),
        "main",
        "http://127.0.0.1:1".to_string(),
        false,
        true,
        Some("not-a-listener-address"),
    );
    let error = match result {
        Ok(_) => panic!("invalid runtime config started a listener"),
        Err(error) => error,
    };
    let config_errors = error
        .downcast_ref::<ConfigErrors>()
        .expect("runtime config error");
    let rendered = config_errors.to_string();
    for key in [
        "PRODEX_RUNTIME_PROXY_WORKER_COUNT",
        "PRODEX_RUNTIME_PROXY_PROFILE_INFLIGHT_SOFT_LIMIT",
        "PRODEX_RUNTIME_PROXY_PROFILE_INFLIGHT_HARD_LIMIT",
        "PRODEX_RUNTIME_PROXY_MAX_REQUEST_BODY_BYTES",
    ] {
        assert!(
            rendered.contains(key),
            "missing error for {key}: {rendered}"
        );
    }
    assert!(!rendered.contains("fixture-private-value"));
    assert!(!log_dir.exists());
}

#[test]
fn secure_websocket_proxy_fallback_matches_native_codex_precedence() {
    let _env = TestEnvVarGuard::lock();
    let directory = TestTempDir::new("prodex-runtime-config-proxy");
    let paths = app_paths(&directory);
    let secure = Some("http://secure.example.com:1");
    let plain = Some("http://plain.example.com:2");
    let all = Some("http://all.example.com:3");
    for (https_proxy, http_proxy, all_proxy, expected_wss, expected_https) in [
        (secure, plain, all, secure, secure),
        (None, plain, all, plain, all),
        (None, plain, None, plain, None),
        (None, None, all, all, all),
    ] {
        let environment = RuntimeConfigEnvironment::read_with(|key| {
            match key {
                "HTTPS_PROXY" => https_proxy,
                "HTTP_PROXY" => http_proxy,
                "ALL_PROXY" => all_proxy,
                _ => None,
            }
            .map(OsString::from)
        });
        let config = RuntimeConfig::from_environment(&paths, environment, None).unwrap();
        let transport = config.websocket_environment;
        assert_eq!(
            transport.proxy_url("wss"),
            expected_wss.map(|url| url.parse().unwrap())
        );
        assert_eq!(
            transport.proxy_url("https"),
            expected_https.map(|url| url.parse().unwrap())
        );
    }
}
