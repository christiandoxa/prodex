use anyhow::Result;
use chrono::Local;
use prodex_runtime_broker::{RuntimeBrokerBootstrap, read_runtime_broker_bootstrap};
use redaction::redaction_redact_secret_like_text;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use crate::{
    AppPaths, RUNTIME_BROKER_IDLE_GRACE_SECONDS, RUNTIME_BROKER_LEASE_SCAN_INTERVAL_MS,
    RUNTIME_BROKER_POLL_INTERVAL_MS, RUNTIME_PROXY_OPENAI_MOUNT_PATH, RuntimeBrokerArgs,
    RuntimeBrokerMetadata, RuntimeBrokerRegistry, RuntimeRotationProxy, RuntimeRotationProxyListen,
    RuntimeRotationProxyStartOptions, audit_log_event, cleanup_runtime_broker_stale_leases,
    register_runtime_broker_metadata, register_runtime_proxy_persistence_mode,
    remove_runtime_broker_capability_if_matches,
    remove_runtime_broker_registry_if_instance_matches, runtime_broker_startup_grace_seconds,
    runtime_current_prodex_version_identity, runtime_process_birth_identity,
    runtime_proxy_log_to_path, runtime_upstream_proxy_mode_label, save_runtime_broker_artifacts,
    start_runtime_rotation_proxy_with_options, try_acquire_runtime_owner_lock,
};

pub(crate) fn handle_runtime_broker(_args: RuntimeBrokerArgs) -> Result<()> {
    let bootstrap = read_runtime_broker_bootstrap(std::io::stdin().lock())?;
    let paths = AppPaths::discover()?;
    let mut proxy = start_runtime_broker_proxy(&paths, &bootstrap)?;
    if proxy.owner_lock.is_none() {
        runtime_proxy_log_to_path(
            &proxy.log_path,
            "runtime_broker_persistence_follower reason=owner_lock_busy",
        );
    }

    let metadata = runtime_broker_publish_start(&paths, &bootstrap, &proxy)?;

    let startup_grace_until =
        metadata
            .started_at
            .saturating_add(runtime_broker_startup_grace_seconds(
                proxy.runtime_config.broker_ready_timeout_ms,
            ));
    let poll_interval = Duration::from_millis(RUNTIME_BROKER_POLL_INTERVAL_MS);
    let lease_scan_interval = Duration::from_millis(
        RUNTIME_BROKER_LEASE_SCAN_INTERVAL_MS.max(RUNTIME_BROKER_POLL_INTERVAL_MS),
    );
    wait_for_runtime_broker_idle(
        &paths,
        &bootstrap.broker_key,
        &mut proxy,
        startup_grace_until,
        poll_interval,
        lease_scan_interval,
    );

    drop(proxy);
    remove_runtime_broker_registry_if_instance_matches(
        &paths,
        &bootstrap.broker_key,
        &bootstrap.instance_id,
    );
    remove_runtime_broker_capability_if_matches(
        &paths,
        &bootstrap.broker_key,
        &bootstrap.instance_id,
        &bootstrap.admin_token,
    );
    Ok(())
}

fn start_runtime_broker_proxy(
    paths: &AppPaths,
    bootstrap: &RuntimeBrokerBootstrap,
) -> Result<RuntimeRotationProxy> {
    let (state, registrations) =
        crate::app_state::load_app_state_with_registration_recovery(paths)?.value;
    anyhow::ensure!(
        state.profiles.contains_key(&bootstrap.current_profile),
        "profile '{}' is missing from the runtime broker startup state",
        bootstrap.current_profile
    );
    start_runtime_rotation_proxy_with_options(RuntimeRotationProxyStartOptions {
        paths,
        state: &state,
        profile_registrations: Some(&registrations),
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
}

fn wait_for_runtime_broker_idle(
    paths: &AppPaths,
    broker_key: &str,
    proxy: &mut RuntimeRotationProxy,
    startup_grace_until: i64,
    poll_interval: Duration,
    lease_scan_interval: Duration,
) {
    let mut idle_started_at = None;
    let mut cached_live_leases = 0usize;
    let mut last_lease_scan_at = Instant::now() - lease_scan_interval;
    let mut last_owner_promotion_attempt_at = Instant::now() - lease_scan_interval;
    loop {
        let active_requests = proxy.active_request_count.load(Ordering::SeqCst);
        if proxy.owner_lock.is_none()
            && last_owner_promotion_attempt_at.elapsed() >= lease_scan_interval
        {
            runtime_broker_try_promote_persistence_owner(paths, proxy);
            last_owner_promotion_attempt_at = Instant::now();
        }
        if active_requests == 0 && last_lease_scan_at.elapsed() >= lease_scan_interval {
            cached_live_leases = cleanup_runtime_broker_stale_leases(paths, broker_key);
            last_lease_scan_at = Instant::now();
        }
        if runtime_broker_idle_tick(
            proxy,
            broker_key,
            startup_grace_until,
            active_requests,
            cached_live_leases,
            &mut idle_started_at,
        ) {
            break;
        }
        thread::sleep(poll_interval);
    }
}

fn runtime_broker_idle_tick(
    proxy: &RuntimeRotationProxy,
    broker_key: &str,
    startup_grace_until: i64,
    active_requests: usize,
    cached_live_leases: usize,
    idle_started_at: &mut Option<i64>,
) -> bool {
    let now = Local::now().timestamp();
    let startup_grace_elapsed = now >= startup_grace_until;
    let idle_elapsed_seconds =
        if startup_grace_elapsed && active_requests == 0 && cached_live_leases == 0 {
            now.saturating_sub(*idle_started_at.get_or_insert(now))
        } else {
            0
        };
    match prodex_runtime_broker::runtime_broker_idle_plan(
        startup_grace_elapsed,
        active_requests,
        cached_live_leases,
        idle_elapsed_seconds,
        RUNTIME_BROKER_IDLE_GRACE_SECONDS,
    )
    .expect("kernel runtime broker idle policy returned invalid output")
    {
        prodex_runtime_broker::BrokerIdleDecision::Reset => {
            *idle_started_at = None;
            false
        }
        prodex_runtime_broker::BrokerIdleDecision::Wait => false,
        prodex_runtime_broker::BrokerIdleDecision::Shutdown => {
            runtime_proxy_log_to_path(
                &proxy.log_path,
                &format!(
                    "runtime_broker_idle_shutdown broker_key={broker_key} idle_seconds={idle_elapsed_seconds}"
                ),
            );
            true
        }
    }
}

pub(crate) fn runtime_broker_publish_start(
    paths: &AppPaths,
    bootstrap: &RuntimeBrokerBootstrap,
    proxy: &RuntimeRotationProxy,
) -> Result<RuntimeBrokerMetadata> {
    let current_identity = runtime_current_prodex_version_identity();
    let metadata = RuntimeBrokerMetadata {
        broker_key: bootstrap.broker_key.clone(),
        listen_addr: proxy.listen_addr.to_string(),
        started_at: Local::now().timestamp(),
        current_profile: bootstrap.current_profile.clone(),
        include_code_review: bootstrap.include_code_review,
        upstream_no_proxy: bootstrap.upstream_no_proxy,
        instance_id: bootstrap.instance_id.clone(),
        admin_token: bootstrap.admin_token.clone(),
        prodex_version: current_identity.prodex_version.clone(),
        executable_path: current_identity
            .executable_path
            .as_ref()
            .map(|path| path.display().to_string()),
        executable_sha256: current_identity.executable_sha256.clone(),
    };
    let registry = RuntimeBrokerRegistry {
        pid: std::process::id(),
        process_birth_identity: runtime_process_birth_identity(std::process::id()),
        listen_addr: proxy.listen_addr.to_string(),
        started_at: metadata.started_at,
        upstream_base_url: bootstrap.upstream_base_url.clone(),
        include_code_review: bootstrap.include_code_review,
        upstream_no_proxy: bootstrap.upstream_no_proxy,
        upstream_transport_identity: Some(proxy.runtime_config.upstream_transport_identity.clone()),
        smart_context_enabled: bootstrap.smart_context_enabled,
        current_profile: bootstrap.current_profile.clone(),
        instance_id: bootstrap.instance_id.clone(),
        prodex_version: current_identity.prodex_version.clone(),
        executable_path: current_identity
            .executable_path
            .as_ref()
            .map(|path| path.display().to_string()),
        executable_sha256: current_identity.executable_sha256.clone(),
        openai_mount_path: Some(RUNTIME_PROXY_OPENAI_MOUNT_PATH.to_string()),
        realtime_ws_addr: proxy.realtime_ws_sidecar_addr.map(|addr| addr.to_string()),
    };
    save_runtime_broker_artifacts(
        paths,
        &bootstrap.broker_key,
        &bootstrap.instance_id,
        &bootstrap.admin_token,
        &registry,
    )?;
    register_runtime_broker_metadata(&proxy.log_path, metadata.clone());
    runtime_proxy_log_to_path(
        &proxy.log_path,
        &format!(
            "runtime_broker_started listen_addr={} broker_key={} current_profile={} include_code_review={} smart_context_enabled={} upstream_proxy_mode={} prodex_version={} executable_path={} executable_sha256={}",
            proxy.listen_addr,
            bootstrap.broker_key,
            bootstrap.current_profile,
            bootstrap.include_code_review,
            bootstrap.smart_context_enabled,
            runtime_upstream_proxy_mode_label(bootstrap.upstream_no_proxy),
            metadata.prodex_version.as_deref().unwrap_or("-"),
            metadata.executable_path.as_deref().unwrap_or("-"),
            metadata.executable_sha256.as_deref().unwrap_or("-")
        ),
    );
    audit_log_event(
        "runtime_broker",
        "start",
        "success",
        serde_json::json!({
            "broker_key": bootstrap.broker_key,
            "listen_addr": proxy.listen_addr.to_string(),
            "current_profile": bootstrap.current_profile,
            "include_code_review": bootstrap.include_code_review,
            "smart_context_enabled": bootstrap.smart_context_enabled,
            "upstream_proxy_mode": runtime_upstream_proxy_mode_label(bootstrap.upstream_no_proxy),
            "upstream_base_url": bootstrap.upstream_base_url,
            "prodex_version": metadata.prodex_version,
            "executable_path": metadata.executable_path,
            "executable_sha256": metadata.executable_sha256,
        }),
    )?;
    Ok(metadata)
}

fn runtime_broker_try_promote_persistence_owner(
    paths: &AppPaths,
    proxy: &mut RuntimeRotationProxy,
) {
    if proxy.owner_lock.is_some() {
        return;
    }
    match try_acquire_runtime_owner_lock(paths) {
        Ok(Some(owner_lock)) => {
            proxy.owner_lock = Some(owner_lock);
            register_runtime_proxy_persistence_mode(&proxy.log_path, true);
            runtime_proxy_log_to_path(
                &proxy.log_path,
                "runtime_broker_persistence_promoted role=owner",
            );
        }
        Ok(None) => {}
        Err(err) => runtime_proxy_log_to_path(
            &proxy.log_path,
            &runtime_broker_persistence_promotion_error_log(&err),
        ),
    }
}

fn runtime_broker_persistence_promotion_error_log(err: &anyhow::Error) -> String {
    format!(
        "runtime_broker_persistence_promotion_error error={}",
        redaction_redact_secret_like_text(&format!("{err:#}"))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_broker_rejects_missing_bootstrap_profile() {
        let root = crate::test_support::TestTempDir::new("runtime-broker-bootstrap-profile");
        let _logs = crate::TestEnvVarGuard::set(
            "PRODEX_RUNTIME_LOG_DIR",
            &root.path().join("logs").to_string_lossy(),
        );
        let paths = AppPaths {
            root: root.path().to_path_buf(),
            state_file: root.path().join("state.json"),
            managed_profiles_root: root.path().join("profiles"),
            shared_codex_root: root.path().join("shared"),
            legacy_shared_codex_root: root.path().join("legacy-shared"),
        };
        let bootstrap = RuntimeBrokerBootstrap {
            current_profile: "missing".to_string(),
            upstream_base_url: "http://127.0.0.1:9".to_string(),
            include_code_review: false,
            upstream_no_proxy: true,
            smart_context_enabled: false,
            model_context_window_tokens: None,
            broker_key: "fixture-broker".to_string(),
            instance_id: "fixture-instance".to_string(),
            admin_token: crate::runtime_broker_test_secret("fixture-admin"),
            listen_addr: None,
        };

        let error = match start_runtime_broker_proxy(&paths, &bootstrap) {
            Ok(proxy) => {
                drop(proxy);
                panic!("broker proxy started without its bootstrap profile");
            }
            Err(error) => error,
        };
        assert!(error.to_string().contains("profile 'missing'"), "{error:#}");
        assert!(!paths.root.join("logs").exists());
    }

    #[test]
    fn broker_persistence_promotion_error_log_redacts_secret_like_chain() {
        let err = anyhow::anyhow!("failed: Authorization: Bearer broker-owner-token")
            .context("owner promotion failed");

        let message = runtime_broker_persistence_promotion_error_log(&err);

        assert!(message.contains("runtime_broker_persistence_promotion_error"));
        assert!(message.contains("owner promotion failed"));
        assert!(message.contains("Authorization: Bearer <redacted>"));
        assert!(!message.contains("broker-owner-token"));
    }
}
