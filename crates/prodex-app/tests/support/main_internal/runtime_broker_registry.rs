#[path = "runtime_broker_registry/dead_registry.rs"]
mod dead_registry;
#[path = "../test_wait.rs"]
mod test_wait;

use std::os::unix::fs::PermissionsExt;
use std::process::Child;

use super::*;
use test_wait::wait_for_poll;

fn wait_for_runtime_process_row(pid: u32) {
    wait_for_poll(
        "runtime broker process to appear",
        Duration::from_secs(2),
        Duration::from_millis(10),
        || {
            collect_process_rows()
                .into_iter()
                .any(|row| row.pid == pid)
                .then_some(())
        },
    );
}

fn wait_for_runtime_process_alive(pid: u32) {
    wait_for_poll(
        "runtime broker process to become alive",
        Duration::from_secs(2),
        Duration::from_millis(10),
        || runtime_process_pid_alive(pid).then_some(()),
    );
}

fn wait_for_runtime_child_exit(child: &mut Child) {
    wait_for_poll(
        "runtime broker child to exit",
        Duration::from_secs(2),
        Duration::from_millis(20),
        || match child.try_wait().expect("child wait should succeed") {
            Some(_) => Some(()),
            None => None,
        },
    );
}

#[test]
fn runtime_broker_client_ignores_proxy_env_for_local_control_requests() {
    let _env_guard = TestEnvVarGuard::lock();
    let _request_method_guard = TestEnvVarGuard::unset("REQUEST_METHOD");
    let _no_proxy_guard = TestEnvVarGuard::unset("NO_PROXY");
    let _lower_no_proxy_guard = TestEnvVarGuard::unset("no_proxy");
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let broker_key = "local-control";
    save_runtime_broker_test_capability(&paths, broker_key, "instance", "secret");

    let target = TinyServer::http("127.0.0.1:0").expect("target server should bind");
    let target_addr = target
        .server_addr()
        .to_ip()
        .expect("target server should expose TCP address");
    let proxy = TinyServer::http("127.0.0.1:0").expect("proxy trap should bind");
    let proxy_addr = proxy
        .server_addr()
        .to_ip()
        .expect("proxy trap should expose TCP address");

    let proxy_url = format!("http://{proxy_addr}");
    let _http_proxy_guard = TestEnvVarGuard::set("HTTP_PROXY", &proxy_url);
    let _lower_http_proxy_guard = TestEnvVarGuard::set("http_proxy", &proxy_url);
    let _all_proxy_guard = TestEnvVarGuard::set("ALL_PROXY", &proxy_url);
    let _lower_all_proxy_guard = TestEnvVarGuard::set("all_proxy", &proxy_url);

    let client = runtime_broker_client().expect("broker client should build");
    let identity = runtime_current_prodex_binary_identity();
    let registry = RuntimeBrokerRegistry {
        pid: std::process::id(),
        process_birth_identity: runtime_process_birth_identity(std::process::id()),
        listen_addr: target_addr.to_string(),
        started_at: Local::now().timestamp(),
        upstream_base_url: "https://chatgpt.com/backend-api".to_string(),
        include_code_review: false,
        upstream_no_proxy: false,
        upstream_transport_identity: Some(
            crate::runtime_config::RuntimeConfig::compatibility_current()
                .upstream_transport_identity,
        ),
        smart_context_enabled: false,
        current_profile: "main".to_string(),
        instance_id: "instance".to_string(),
        prodex_version: identity.prodex_version,
        executable_path: identity
            .executable_path
            .map(|path| path.display().to_string()),
        executable_sha256: identity.executable_sha256,
        openai_mount_path: Some(RUNTIME_PROXY_OPENAI_MOUNT_PATH.to_string()),
        realtime_ws_addr: None,
    };

    // A cold binary identity lookup hashes this test executable before either receive window opens.
    let target_thread = thread::spawn(move || {
        let request = target
            .recv_timeout(Duration::from_secs(2))
            .expect("target health receive should not fail")
            .expect("target health request should arrive");
        assert_eq!(request.url(), "/__prodex/runtime/health");
        let body = serde_json::to_string(&RuntimeBrokerHealth {
            pid: std::process::id(),
            started_at: Local::now().timestamp(),
            current_profile: "main".to_string(),
            include_code_review: false,
            active_requests: 0,
            instance_id: "instance".to_string(),
            persistence_role: "owner".to_string(),
            prodex_version: Some(runtime_current_prodex_version().to_string()),
            executable_path: None,
            executable_sha256: None,
        })
        .expect("health body should serialize");
        let mut response = TinyResponse::from_string(body).with_status_code(200);
        response.add_header(
            TinyHeader::from_bytes("Content-Type", "application/json")
                .expect("content type header should build"),
        );
        request
            .respond(response)
            .expect("target health response should send");
    });
    let proxy_hit = Arc::new(AtomicBool::new(false));
    let proxy_hit_for_thread = Arc::clone(&proxy_hit);
    let proxy_thread = thread::spawn(move || {
        if let Ok(Some(request)) = proxy.recv_timeout(Duration::from_millis(300)) {
            proxy_hit_for_thread.store(true, Ordering::SeqCst);
            let _ = request.respond(TinyResponse::from_string("proxy trap").with_status_code(502));
        }
    });
    let health = probe_runtime_broker_health(&client, &paths, broker_key, &registry)
        .expect("broker health probe should succeed through direct local connection");

    target_thread
        .join()
        .expect("target health thread should finish");
    proxy_thread
        .join()
        .expect("proxy trap thread should finish");
    assert_eq!(
        health.as_ref().map(|health| health.instance_id.as_str()),
        Some("instance")
    );
    assert!(
        !proxy_hit.load(Ordering::SeqCst),
        "local runtime broker control request should not use http_proxy"
    );
}

#[test]
fn runtime_broker_realtime_endpoint_requires_loopback_and_preserves_mount() {
    let mut registry = RuntimeBrokerRegistry {
        pid: 42,
        process_birth_identity: None,
        listen_addr: "127.0.0.1:4567".to_string(),
        started_at: 100,
        upstream_base_url: "https://upstream.example".to_string(),
        include_code_review: false,
        upstream_no_proxy: false,
        upstream_transport_identity: Some(crate::runtime_config::RuntimeConfig::compatibility_current().upstream_transport_identity),
        smart_context_enabled: false,
        current_profile: "work".to_string(),
        instance_id: "instance".to_string(),
        prodex_version: None,
        executable_path: None,
        executable_sha256: None,
        openai_mount_path: Some(RUNTIME_PROXY_OPENAI_MOUNT_PATH.to_string()),
        realtime_ws_addr: Some("127.0.0.1:7654".to_string()),
    };

    assert_eq!(
        runtime_broker_realtime_ws_base_url(&registry, RUNTIME_PROXY_OPENAI_MOUNT_PATH).unwrap(),
        Some("http://127.0.0.1:7654/backend-api/prodex/realtime".to_string())
    );
    registry.realtime_ws_addr = Some("192.0.2.10:7654".to_string());
    assert!(
        runtime_broker_realtime_ws_base_url(&registry, RUNTIME_PROXY_OPENAI_MOUNT_PATH).is_err()
    );
}

#[test]
#[cfg(not(target_os = "macos"))]
fn runtime_broker_openai_mount_path_falls_back_to_running_legacy_broker_version() {
    let temp_dir = TestDir::isolated();
    let script_path = temp_dir.path.join("legacy-prodex.sh");
    fs::write(
        &script_path,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\n  echo 'prodex 0.2.99'\n  exit 0\nfi\nsleep 30\n",
    )
    .expect("legacy broker script should write");
    let mut permissions = fs::metadata(&script_path)
        .expect("legacy broker script metadata should load")
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&script_path, permissions)
        .expect("legacy broker script permissions should update");

    let mut child = Command::new(&script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("legacy broker script should spawn");

    wait_for_runtime_process_row(child.id());

    let registry = RuntimeBrokerRegistry {
        pid: child.id(),
        process_birth_identity: None,
        listen_addr: "127.0.0.1:9".to_string(),
        started_at: Local::now().timestamp(),
        upstream_base_url: "https://chatgpt.com/backend-api".to_string(),
        include_code_review: false,
        upstream_no_proxy: false,
        upstream_transport_identity: Some(crate::runtime_config::RuntimeConfig::compatibility_current().upstream_transport_identity),
        smart_context_enabled: false,
        current_profile: "main".to_string(),
        instance_id: "instance".to_string(),
        prodex_version: None,
        executable_path: None,
        executable_sha256: None,
        openai_mount_path: None,
        realtime_ws_addr: None,
    };

    let mount_path = runtime_broker_openai_mount_path(&registry)
        .expect("legacy broker mount path should resolve from running broker version");

    let _ = child.kill();
    let _ = child.wait();

    assert_eq!(mount_path, "/backend-api/prodex/v0.2.99");
}

#[test]
fn runtime_broker_command_registers_follower_when_owner_lock_is_busy() {
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let state = AppState {
        active_profile: Some("main".to_string()),
        profiles: ["main", "second"]
            .into_iter()
            .map(|name| {
                let codex_home = temp_dir.path.join("homes").join(name);
                write_auth_json(&codex_home.join("auth.json"), &format!("{name}-account"));
                (
                    name.to_string(),
                    ProfileEntry {
                        codex_home,
                        managed: true,
                        email: Some(format!("{name}@example.com")),
                        provider: ProfileProvider::Openai,
                    },
                )
            })
            .collect(),
        last_run_selected_at: BTreeMap::new(),
        response_profile_bindings: BTreeMap::new(),
        session_profile_bindings: BTreeMap::new(),
    };
    state
        .save(&paths)
        .expect("runtime broker test state should save");
    fs::set_permissions(&paths.root, fs::Permissions::from_mode(0o700))
        .expect("runtime broker test root should be private");
    let _owner_lock = try_acquire_runtime_owner_lock(&paths)
        .expect("owner lock should open")
        .expect("owner lock should be held by the existing broker");

    let broker_key = "follower-ready-broker".to_string();
    let bootstrap = prodex_runtime_broker::RuntimeBrokerBootstrap {
        current_profile: "main".to_string(),
        upstream_base_url: "http://127.0.0.1:9/backend-api".to_string(),
        include_code_review: false,
        upstream_no_proxy: true,
        smart_context_enabled: true,
        model_context_window_tokens: None,
        broker_key: broker_key.clone(),
        instance_id: "follower-ready-instance".to_string(),
        admin_token: runtime_broker_test_secret("follower-ready-admin"),
        listen_addr: None,
    };

    let proxy = start_runtime_rotation_proxy_with_options(RuntimeRotationProxyStartOptions {
        paths: &paths,
        state: &state,
        profile_registrations: None,
        current_profile: &bootstrap.current_profile,
        upstream_base_url: bootstrap.upstream_base_url.clone(),
        include_code_review: bootstrap.include_code_review,
        upstream_no_proxy: bootstrap.upstream_no_proxy,
        auto_redeem: false,
        smart_context_enabled: bootstrap.smart_context_enabled,
        presidio_redaction_enabled: false,
        model_context_window_tokens: bootstrap.model_context_window_tokens,
        listen: bootstrap
            .listen_addr
            .as_deref()
            .map(RuntimeRotationProxyListen::Preferred),
    })
    .expect("follower runtime broker proxy should start");
    assert!(
        proxy.owner_lock.is_none(),
        "held owner lock should force follower persistence mode"
    );
    runtime_broker_publish_start(&paths, &bootstrap, &proxy)
        .expect("follower runtime broker should publish registry");
    let registry = load_runtime_broker_registry(&paths, &broker_key)
        .expect("runtime broker registry should load")
        .expect("follower runtime broker registry should be present");
    let client = runtime_broker_client().expect("runtime broker client should build");
    let endpoint = runtime_proxy_endpoint_from_registry(&paths, &broker_key, &registry, &client)
        .expect("published broker endpoint should resolve");
    let log_target = endpoint
        .recovery_log_target()
        .expect("broker endpoint should expose an authenticated recovery log target");
    assert!(matches!(&log_target, RuntimeRecoveryLogTarget::Broker(_)));
    log_target.log("runtime_recovery retry_layer=session recovery_outcome=test");
    let health = probe_runtime_broker_health(&client, &paths, &broker_key, &registry)
        .expect("follower runtime broker health probe should succeed")
        .expect("follower runtime broker should respond");

    assert_eq!(health.current_profile, "main");
    assert_eq!(health.persistence_role, "follower");
    assert_eq!(health.instance_id, "follower-ready-instance");
    assert!(
        !serde_json::to_string(&health)
            .unwrap()
            .contains("follower-ready-admin")
    );
    assert!(!crate::read_runtime_proxy_test_log(&proxy.log_path).contains("follower-ready-admin"));
    assert!(
        crate::read_runtime_proxy_test_log(&proxy.log_path)
            .contains("runtime_recovery retry_layer=session recovery_outcome=test")
    );

    activate_runtime_broker_profile(&client, &paths, &broker_key, &registry, "second")
        .expect("authenticated broker activation should succeed");
    let activated = probe_runtime_broker_health(&client, &paths, &broker_key, &registry)
        .expect("health probe should succeed after activation")
        .expect("follower runtime broker should respond after activation");
    assert_eq!(activated.current_profile, "second");
}

#[test]
#[cfg(not(target_os = "macos"))]
fn wait_for_existing_runtime_broker_recovery_or_exit_replaces_mismatched_live_broker() {
    let _timeout_guard = TestEnvVarGuard::set("PRODEX_RUNTIME_BROKER_READY_TIMEOUT_MS", "500");
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let broker_key = "replace-version-mismatch";
    let script_path = temp_dir.path.join("mismatched-broker.sh");
    fs::write(
        &script_path,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\n  echo 'prodex 0.0.1'\n  exit 0\nfi\nsleep 30\n",
    )
    .expect("mismatched broker script should write");
    let mut permissions = fs::metadata(&script_path)
        .expect("mismatched broker script metadata should load")
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&script_path, permissions)
        .expect("mismatched broker script permissions should update");

    let mut child = Command::new(&script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("mismatched broker script should spawn");

    wait_for_runtime_process_alive(child.id());
    let process_identity = runtime_process_prodex_binary_identity(child.id());

    let registry = RuntimeBrokerRegistry {
        pid: child.id(),
        process_birth_identity: runtime_process_birth_identity(child.id()),
        listen_addr: "127.0.0.1:9".to_string(),
        started_at: Local::now().timestamp(),
        upstream_base_url: "http://127.0.0.1:12345/backend-api".to_string(),
        include_code_review: false,
        upstream_no_proxy: false,
        upstream_transport_identity: Some(crate::runtime_config::RuntimeConfig::compatibility_current().upstream_transport_identity),
        smart_context_enabled: false,
        current_profile: "main".to_string(),
        instance_id: "instance".to_string(),
        prodex_version: Some("0.0.1".to_string()),
        executable_path: process_identity
            .executable_path
            .map(|path| path.display().to_string()),
        executable_sha256: None,
        openai_mount_path: Some(RUNTIME_PROXY_OPENAI_MOUNT_PATH.to_string()),
        realtime_ws_addr: None,
    };
    save_runtime_broker_registry(&paths, broker_key, &registry)
        .expect("mismatched broker registry should save");
    save_runtime_broker_test_capability(&paths, broker_key, "instance", "secret");
    let client = runtime_broker_client().expect("broker client should build");

    let recovered = wait_for_existing_runtime_broker_recovery_or_exit(
        &client,
        &paths,
        broker_key,
        &registry.upstream_base_url,
        registry.include_code_review,
        registry.upstream_no_proxy,
    )
    .expect("wait should not fail");

    wait_for_runtime_child_exit(&mut child);

    assert!(
        recovered.is_none(),
        "mismatched broker version should not be reused"
    );
    assert!(
        !runtime_process_pid_alive(registry.pid),
        "mismatched live broker should be terminated during replacement"
    );
    assert!(
        load_runtime_broker_registry(&paths, broker_key)
            .expect("registry reload should succeed")
            .is_none(),
        "terminated mismatched broker should clear its registry"
    );
}

#[test]
#[cfg(not(target_os = "macos"))]
fn wait_for_existing_runtime_broker_recovery_or_exit_yields_mismatched_live_broker_with_active_requests()
 {
    let _timeout_guard = TestEnvVarGuard::set("PRODEX_RUNTIME_BROKER_READY_TIMEOUT_MS", "2000");
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let broker_key = "defer-version-mismatch";
    let mut child = Command::new("sleep")
        .arg("30")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("busy mismatched broker process should spawn");
    let child_pid = child.id();
    wait_for_runtime_process_alive(child_pid);
    let child_executable_path = runtime_process_executable_path(child_pid)
        .expect("busy broker executable path should be observable");

    let server = TinyServer::http("127.0.0.1:0").expect("busy health server should bind");
    let listen_addr = server
        .server_addr()
        .to_ip()
        .expect("busy health server should expose a TCP address");
    let health_thread = thread::spawn(move || {
        if let Ok(Some(request)) = server.recv_timeout(Duration::from_secs(5)) {
            let body = serde_json::to_string(&RuntimeBrokerHealth {
                pid: child_pid,
                started_at: Local::now().timestamp(),
                current_profile: "main".to_string(),
                include_code_review: false,
                active_requests: 2,
                instance_id: "instance".to_string(),
                persistence_role: "owner".to_string(),
                prodex_version: Some("0.0.1".to_string()),
                executable_path: Some("/tmp/busy-mismatched-broker.sh".to_string()),
                executable_sha256: None,
            })
            .expect("busy health response should serialize");
            let response = TinyResponse::from_string(body).with_status_code(200);
            request
                .respond(response)
                .expect("busy health response should send");
        }
    });

    let registry = RuntimeBrokerRegistry {
        pid: child_pid,
        process_birth_identity: runtime_process_birth_identity(child_pid),
        listen_addr: listen_addr.to_string(),
        started_at: Local::now().timestamp(),
        upstream_base_url: "http://127.0.0.1:12345/backend-api".to_string(),
        include_code_review: false,
        upstream_no_proxy: false,
        upstream_transport_identity: Some(crate::runtime_config::RuntimeConfig::compatibility_current().upstream_transport_identity),
        smart_context_enabled: false,
        current_profile: "main".to_string(),
        instance_id: "instance".to_string(),
        prodex_version: Some("0.0.1".to_string()),
        executable_path: Some(child_executable_path.display().to_string()),
        executable_sha256: None,
        openai_mount_path: Some(RUNTIME_PROXY_OPENAI_MOUNT_PATH.to_string()),
        realtime_ws_addr: None,
    };
    save_runtime_broker_registry(&paths, broker_key, &registry)
        .expect("busy mismatched broker registry should save");
    save_runtime_broker_test_capability(&paths, broker_key, "instance", "secret");
    let client = runtime_broker_client().expect("broker client should build");

    let started_at = Instant::now();
    let recovered = wait_for_existing_runtime_broker_recovery_or_exit(
        &client,
        &paths,
        broker_key,
        &registry.upstream_base_url,
        registry.include_code_review,
        registry.upstream_no_proxy,
    )
    .expect("wait should not fail");
    let elapsed = started_at.elapsed();

    assert!(
        recovered.is_none(),
        "busy mismatched broker should not be reused"
    );
    assert!(
        runtime_process_pid_alive(registry.pid),
        "busy mismatched broker should stay alive while it still serves active requests"
    );
    assert!(
        elapsed < Duration::from_millis(1_000),
        "launcher should yield quickly to spawn a current broker instead of waiting for a busy stale broker: {elapsed:?}"
    );
    // Registry retention is conditional on process ownership remaining provable.
    // If ownership becomes unprovable between observations, production safely prunes
    // the registry while still leaving the busy process untouched. The deterministic
    // version-guard unit test covers DeferredActiveRequests -> Replaced semantics.
    let child_lease = create_runtime_broker_lease(&paths, broker_key)
        .expect("lease for a live client PID should be created");
    let lease_only_outcome =
        replace_runtime_broker_if_version_mismatch_with_health(&paths, broker_key, &registry, None);
    let _ = child.kill();
    let _ = child.wait();
    health_thread
        .join()
        .expect("busy mismatched health thread should join");
    assert_eq!(
        lease_only_outcome.expect("version guard should evaluate the live client lease"),
        RuntimeBrokerVersionGuardOutcome::DeferredActiveRequests
    );
    assert!(child_lease.path.is_file());
}

#[test]
#[cfg(not(target_os = "macos"))]
fn find_compatible_runtime_broker_registry_discovers_other_broker_key() {
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let script_path = temp_dir.path.join("current-version-broker.sh");
    fs::write(
        &script_path,
        format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\n  echo 'prodex {}'\n  exit 0\nfi\nwhile :; do\n  sleep 30\ndone\n",
            runtime_current_prodex_version()
        ),
    )
    .expect("current-version broker script should write");
    let mut permissions = fs::metadata(&script_path)
        .expect("current-version broker script metadata should load")
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&script_path, permissions)
        .expect("current-version broker script permissions should update");
    let mut child = Command::new(&script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("current-version broker script should spawn");
    wait_for_runtime_process_alive(child.id());
    let child_executable_path = runtime_process_executable_path(child.id())
        .expect("current-version broker executable path should be observable");

    let server = TinyServer::http("127.0.0.1:0").expect("health server should bind");
    let listen_addr = server
        .server_addr()
        .to_ip()
        .expect("health server should expose a TCP address");
    let registry = RuntimeBrokerRegistry {
        pid: child.id(),
        process_birth_identity: runtime_process_birth_identity(child.id()),
        listen_addr: listen_addr.to_string(),
        started_at: Local::now().timestamp(),
        upstream_base_url: "https://chatgpt.com/backend-api".to_string(),
        include_code_review: false,
        upstream_no_proxy: false,
        upstream_transport_identity: Some(crate::runtime_config::RuntimeConfig::compatibility_current().upstream_transport_identity),
        smart_context_enabled: false,
        current_profile: "main".to_string(),
        instance_id: "legacy-instance".to_string(),
        prodex_version: None,
        executable_path: Some(child_executable_path.display().to_string()),
        executable_sha256: None,
        openai_mount_path: Some("/backend-api/prodex/v0.2.99".to_string()),
        realtime_ws_addr: None,
    };
    save_runtime_broker_registry(&paths, "legacy-key", &registry)
        .expect("legacy broker registry should save");
    save_runtime_broker_test_capability(&paths, "legacy-key", "legacy-instance", "secret");

    // A live broker with an unknown or different outbound policy must not be
    // reused or signalled. Its current sessions may still depend on that policy.
    let client = runtime_broker_client().expect("broker client should build");
    for identity in [None, Some("different-transport-fixture".to_owned())] {
        let mut different = registry.clone();
        different.upstream_transport_identity = identity;
        save_runtime_broker_registry(&paths, "legacy-key", &different).unwrap();
        assert!(find_compatible_runtime_broker_registry(
            &client, &paths, "current-key", &registry.upstream_base_url, false, false,
        ).unwrap().is_none());
        assert!(runtime_process_pid_alive(child.id()));
        assert!(load_runtime_broker_registry(&paths, "legacy-key").unwrap().is_some());
        assert!(server.try_recv().unwrap().is_none(), "mismatched transport must not be probed");
    }
    save_runtime_broker_registry(&paths, "legacy-key", &registry).unwrap();

    let health_thread = thread::spawn(move || {
        let request = server.recv().expect("health request should arrive");
        let body = serde_json::to_string(&RuntimeBrokerHealth {
            pid: std::process::id(),
            started_at: Local::now().timestamp(),
            current_profile: "main".to_string(),
            include_code_review: false,
            active_requests: 0,
            instance_id: "legacy-instance".to_string(),
            persistence_role: "owner".to_string(),
            prodex_version: Some(runtime_current_prodex_version().to_string()),
            executable_path: None,
            executable_sha256: None,
        })
        .expect("health payload should serialize");
        let response = TinyResponse::from_string(body).with_status_code(200);
        request
            .respond(response)
            .expect("health response should write");
    });
    let client = runtime_broker_client().expect("broker client should build");

    let discovered = find_compatible_runtime_broker_registry(
        &client,
        &paths,
        "current-key",
        "https://chatgpt.com/backend-api",
        false,
        false,
    )
    .expect("registry scan should not fail")
    .expect("compatible registry should be discovered");

    health_thread
        .join()
        .expect("health server thread should join");
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(discovered.0, "legacy-key");
    assert_eq!(discovered.1.instance_id, "legacy-instance");
}

#[test]
fn wait_for_existing_runtime_broker_recovery_or_exit_yields_after_live_unhealthy_registry_clears() {
    let _timeout_guard = TestEnvVarGuard::set("PRODEX_RUNTIME_BROKER_READY_TIMEOUT_MS", "500");
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let broker_key = "wait-test";
    let script_path = temp_dir.path.join("unhealthy-current-broker.sh");
    fs::write(
        &script_path,
        format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\n  echo 'prodex {}'\n  exit 0\nfi\nsleep 30\n",
            runtime_current_prodex_version()
        ),
    )
    .expect("unhealthy current broker script should write");
    let mut permissions = fs::metadata(&script_path)
        .expect("unhealthy current broker script metadata should load")
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&script_path, permissions)
        .expect("unhealthy current broker script permissions should update");
    let mut child = Command::new(&script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("unhealthy current broker script should spawn");
    wait_for_runtime_process_alive(child.id());

    let registry = RuntimeBrokerRegistry {
        pid: child.id(),
        process_birth_identity: runtime_process_birth_identity(child.id()),
        listen_addr: "127.0.0.1:9".to_string(),
        started_at: Local::now().timestamp(),
        upstream_base_url: "http://127.0.0.1:12345/backend-api".to_string(),
        include_code_review: false,
        upstream_no_proxy: false,
        upstream_transport_identity: Some(crate::runtime_config::RuntimeConfig::compatibility_current().upstream_transport_identity),
        smart_context_enabled: false,
        current_profile: "main".to_string(),
        instance_id: "instance".to_string(),
        prodex_version: Some(runtime_current_prodex_version().to_string()),
        executable_path: None,
        executable_sha256: None,
        openai_mount_path: Some(RUNTIME_PROXY_OPENAI_MOUNT_PATH.to_string()),
        realtime_ws_addr: None,
    };
    save_runtime_broker_registry(&paths, broker_key, &registry)
        .expect("registry should save for wait test");
    save_runtime_broker_test_capability(&paths, broker_key, "instance", "secret");

    let paths_for_clear = paths.clone();
    let instance_id = registry.instance_id.clone();
    let upstream_base_url = registry.upstream_base_url.clone();
    let include_code_review = registry.include_code_review;
    let clear_thread = thread::spawn(move || {
        thread::sleep(Duration::from_millis(75));
        remove_runtime_broker_registry_if_instance_matches(
            &paths_for_clear,
            broker_key,
            &instance_id,
        );
    });
    let client = runtime_broker_client().expect("broker client should build");

    let recovered = wait_for_existing_runtime_broker_recovery_or_exit(
        &client,
        &paths,
        broker_key,
        &upstream_base_url,
        include_code_review,
        false,
    )
    .expect("wait should not fail");

    clear_thread
        .join()
        .expect("registry clear thread should join");
    let _ = child.kill();
    let _ = child.wait();
    assert!(
        recovered.is_none(),
        "wait should yield once the live unhealthy registry clears"
    );
}

#[test]
fn wait_for_existing_runtime_broker_recovery_or_exit_clears_dead_registry_without_probe() {
    dead_registry::wait_for_existing_runtime_broker_recovery_or_exit_clears_dead_registry_without_probe();
}

#[test]
fn runtime_broker_registry_identity_is_exact_for_reads_and_removal() {
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let broker_key = "exact-instance";
    let registry = RuntimeBrokerRegistry {
        pid: std::process::id(),
        process_birth_identity: None,
        listen_addr: "127.0.0.1:4567".to_string(),
        started_at: 100,
        upstream_base_url: "https://upstream.example".to_string(),
        include_code_review: false,
        upstream_no_proxy: false,
        upstream_transport_identity: Some(crate::runtime_config::RuntimeConfig::compatibility_current().upstream_transport_identity),
        smart_context_enabled: false,
        current_profile: "main".to_string(),
        instance_id: "Case-Sensitive-instance".to_string(),
        prodex_version: None,
        executable_path: None,
        executable_sha256: None,
        openai_mount_path: Some(RUNTIME_PROXY_OPENAI_MOUNT_PATH.to_string()),
        realtime_ws_addr: None,
    };
    save_runtime_broker_registry(&paths, broker_key, &registry)
        .expect("registry should save");
    save_runtime_broker_test_capability(&paths, broker_key, &registry.instance_id, "secret");

    assert!(load_runtime_broker_capability(&paths, broker_key, "case-sensitive-instance").is_err());
    assert!(load_runtime_broker_capability(&paths, broker_key, &registry.instance_id).is_ok());
    remove_runtime_broker_registry_if_instance_matches(&paths, broker_key, "case-sensitive-instance");
    assert!(load_runtime_broker_registry(&paths, broker_key)
        .expect("registry should reload")
        .is_some());

    remove_runtime_broker_registry_if_instance_matches(&paths, broker_key, &registry.instance_id);
    assert!(load_runtime_broker_registry(&paths, broker_key)
        .expect("registry should reload after cleanup")
        .is_none());
    assert!(load_runtime_broker_capability(&paths, broker_key, &registry.instance_id).is_err());
}

#[test]
fn find_compatible_runtime_broker_registry_prunes_dead_registry_without_probe() {
    dead_registry::find_compatible_runtime_broker_registry_prunes_dead_registry_without_probe();
}
