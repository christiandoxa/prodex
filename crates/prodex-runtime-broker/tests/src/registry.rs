use super::*;
use std::num::NonZeroUsize;
use std::sync::Arc;

#[test]
fn registry_builds_admin_urls_and_matches_launch_config() {
    let registry = test_registry();

    assert_eq!(
        RuntimeBrokerAdminRoute::from_path("/__prodex/runtime/metrics"),
        Some(RuntimeBrokerAdminRoute::Metrics)
    );
    assert_eq!(
        registry.health_url(),
        "http://127.0.0.1:4567/__prodex/runtime/health"
    );
    assert_eq!(
        registry.metrics_url(),
        "http://127.0.0.1:4567/__prodex/runtime/metrics"
    );
    assert_eq!(
        registry.release_session_affinity_url(),
        "http://127.0.0.1:4567/__prodex/runtime/session-affinity/release"
    );
    assert_eq!(
        RuntimeBrokerAdminRoute::from_path("/__prodex/runtime/session-affinity/release"),
        Some(RuntimeBrokerAdminRoute::ReleaseSessionAffinity)
    );
    assert_eq!(
        registry.log_snapshot_url(),
        "http://127.0.0.1:4567/__prodex/runtime/log/snapshot"
    );
    assert_eq!(
        RuntimeBrokerAdminRoute::from_path("/__prodex/runtime/log/snapshot"),
        Some(RuntimeBrokerAdminRoute::LogSnapshot)
    );
    assert_eq!(
        RuntimeBrokerAdminRoute::from_path("/__prodex/runtime/log/event"),
        Some(RuntimeBrokerAdminRoute::LogEvent)
    );
    assert_eq!(
        registry.log_event_url(),
        "http://127.0.0.1:4567/__prodex/runtime/log/event"
    );
    assert!(registry.matches_launch_config("https://upstream.example", true, false, false));
    assert!(!registry.matches_launch_config("https://other.example", true, false, false));
    assert!(!registry.matches_launch_config("https://upstream.example", true, false, true));
}

#[test]
fn registry_json_defaults_smart_context_disabled() {
    let registry: RuntimeBrokerRegistry = serde_json::from_str(
        r#"{
            "pid": 42,
            "listen_addr": "127.0.0.1:4567",
            "started_at": 100,
            "upstream_base_url": "https://upstream.example",
            "include_code_review": true,
            "current_profile": "work",
            "instance_id": "broker-instance",
            "future_metadata": true
        }"#,
    )
    .expect("registry should deserialize");

    assert!(!registry.smart_context_enabled);
    assert!(registry.matches_launch_config("https://upstream.example", true, false, false));
}

#[test]
fn registry_helpers_format_mount_paths_targets_and_startup_grace() {
    let registry = test_registry();

    assert_eq!(
        runtime_broker_registry_openai_mount_path(&registry).as_deref(),
        Some("/backend-api/prodex")
    );
    assert_eq!(
        runtime_broker_legacy_openai_mount_path("/backend-api/prodex/v", "0.6.0"),
        "/backend-api/prodex/v0.6.0"
    );
    assert_eq!(format_runtime_broker_metrics_targets(&[]), "-");
    assert_eq!(
        format_runtime_broker_metrics_targets(&[
            "http://127.0.0.1:1/metrics".to_string(),
            "http://127.0.0.1:2/metrics".to_string(),
        ]),
        "http://127.0.0.1:1/metrics (+1 more)"
    );
    assert_eq!(runtime_broker_startup_grace_seconds(1_250, 5), 5);
    assert_eq!(runtime_broker_startup_grace_seconds(5_250, 1), 7);
}

#[test]
fn admin_helpers_plan_errors_and_activation_success() {
    let secret = RuntimeBrokerSecret::new("secret").unwrap();
    assert_eq!(
        runtime_broker_validate_admin_token(Some("secret"), &secret),
        Ok(())
    );
    assert_eq!(
        runtime_broker_validate_admin_token(None, &secret),
        Err(runtime_broker_admin_forbidden_error())
    );
    assert_eq!(
        runtime_broker_validate_admin_token(Some("secret-extra"), &secret),
        Err(runtime_broker_admin_forbidden_error())
    );
    assert_eq!(
        runtime_broker_validate_activation_method("GET"),
        Err(RuntimeBrokerAdminError::new(
            405,
            "method_not_allowed",
            "runtime broker activation requires POST",
        ))
    );
    assert_eq!(
        runtime_broker_validate_activation_profile(Some("  work  ")),
        Ok("work".to_string())
    );
    assert_eq!(
        runtime_broker_activation_profile_from_json(br#"{"current_profile":"  work  "}"#),
        Ok("work".to_string())
    );
    assert_eq!(
        runtime_broker_activation_profile_from_json(br#"{"current_profile":""}"#),
        Err(RuntimeBrokerAdminError::new(
            400,
            "invalid_request",
            "runtime broker activation requires a non-empty current_profile",
        ))
    );
    assert!(runtime_broker_validate_activation_profile(Some(" ")).is_err());
    assert_eq!(
        runtime_broker_activation_success("work"),
        RuntimeBrokerActivationSuccess {
            ok: true,
            current_profile: "work".to_string(),
        }
    );
}

#[test]
fn admin_activation_profile_preserves_names_beyond_session_id_limit() {
    for profile in ["a".repeat(257), "雪".repeat(257)] {
        let padded = format!("\u{2003}{profile}\u{2003}");
        let body = serde_json::to_vec(&serde_json::json!({
            "current_profile": padded,
        }))
        .unwrap();
        assert_eq!(
            runtime_broker_activation_profile_from_json(&body),
            Ok(profile)
        );
        assert!(runtime_broker_validate_session_affinity_release_id(Some(&padded)).is_err());
    }
}

#[test]
fn admin_helpers_validate_session_affinity_release() {
    assert_eq!(
        runtime_broker_validate_session_affinity_release_method("GET"),
        Err(RuntimeBrokerAdminError::new(
            405,
            "method_not_allowed",
            "runtime broker session affinity release requires POST",
        ))
    );
    assert_eq!(
        runtime_broker_session_affinity_release_id_from_json(
            br#"{"session_id":" 019f6465-a781-7ea0-95b8-83f5ed79d79c "}"#,
        ),
        Ok("019f6465-a781-7ea0-95b8-83f5ed79d79c".to_string())
    );
    assert!(runtime_broker_session_affinity_release_id_from_json(br#"{"session_id":""}"#).is_err());
    assert_eq!(
        runtime_broker_session_affinity_release_success(),
        RuntimeBrokerSessionAffinityReleaseSuccess { ok: true }
    );
}

#[test]
fn admin_post_methods_and_trimmed_session_byte_bound_are_exact() {
    for (method, allowed) in [
        ("POST", true),
        ("post", false),
        (" POST", false),
        ("POST ", false),
        ("POST\0", false),
    ] {
        assert_eq!(
            runtime_broker_validate_activation_method(method).is_ok(),
            allowed
        );
        assert_eq!(
            runtime_broker_validate_session_affinity_release_method(method).is_ok(),
            allowed
        );
    }

    let session_id = "\u{e9}".repeat(128);
    let padded = format!("\u{2003}{session_id}\u{00a0}");
    assert_eq!(
        runtime_broker_validate_session_affinity_release_id(Some(&padded)),
        Ok(session_id.clone())
    );
    let oversized = format!("{session_id}x");
    assert_eq!(
        runtime_broker_validate_session_affinity_release_id(Some(&oversized)),
        Err(RuntimeBrokerAdminError::new(
            400,
            "invalid_request",
            "runtime broker session affinity release requires a valid session_id",
        ))
    );
}

#[test]
fn snapshot_query_preserves_defaults_duplicates_and_unsigned_numbers() {
    let maximum = NonZeroUsize::new(64).unwrap();
    for (url, after, limit) in [
        ("/snapshot", 0, 64),
        ("/snapshot?", 0, 64),
        ("/snapshot?&&unknown=a=b&&", 0, 64),
        ("/snapshot?after=17&limit=12", 17, 12),
        ("/snapshot?after=1&after=2&limit=3&limit=4", 2, 4),
        ("/snapshot?after=+0007&limit=+064", 7, 64),
        ("/snapshot?after=18446744073709551615", u64::MAX, 64),
        ("/snapshot?AFTER=9&Limit=7&unused=%31", 0, 64),
    ] {
        assert_eq!(
            runtime_broker_parse_log_snapshot_query(url, maximum),
            Ok((after, limit)),
            "{url}"
        );
    }
}

#[test]
fn snapshot_query_retains_first_error_and_exact_query_text() {
    const MALFORMED: &str = "runtime log snapshot query is malformed";
    const CURSOR: &str = "runtime log snapshot cursor is invalid";
    const LIMIT: &str = "runtime log snapshot limit is invalid";
    const BOUND: &str = "runtime log snapshot limit is outside the supported bound";
    let maximum = NonZeroUsize::new(64).unwrap();
    for (url, message) in [
        ("/snapshot?unknown", MALFORMED),
        ("/snapshot?after=1&broken&after=2", MALFORMED),
        ("/snapshot?after=", CURSOR),
        ("/snapshot?after=+", CURSOR),
        ("/snapshot?after=-1", CURSOR),
        ("/snapshot?after= 1", CURSOR),
        ("/snapshot?after=18446744073709551616", CURSOR),
        ("/snapshot?after=%31", CURSOR),
        ("/snapshot?after=\u{ff11}", CURSOR),
        ("/snapshot?limit=1=2", LIMIT),
        ("/snapshot?limit=18446744073709551616", LIMIT),
        ("/snapshot?limit=0", BOUND),
        ("/snapshot?limit=65", BOUND),
        ("/snapshot?limit=0&after=nope", BOUND),
        ("/snapshot?after=nope&limit=0", CURSOR),
    ] {
        assert_eq!(
            runtime_broker_parse_log_snapshot_query(url, maximum),
            Err(RuntimeBrokerAdminError::new(
                400,
                "invalid_request",
                message
            )),
            "{url}"
        );
    }
}

#[test]
fn health_from_metadata_preserves_identity_fields() {
    let metadata = RuntimeBrokerMetadata {
        broker_key: "key".to_string(),
        listen_addr: "127.0.0.1:4567".to_string(),
        started_at: 100,
        current_profile: "work".to_string(),
        include_code_review: true,
        upstream_no_proxy: false,
        instance_id: "broker-token".to_string(),
        admin_token: Arc::new(RuntimeBrokerSecret::new("admin-token").unwrap()),
        prodex_version: Some("0.7.0".to_string()),
        executable_path: Some("/tmp/prodex".to_string()),
        executable_sha256: Some("abc123".to_string()),
    };

    let health = RuntimeBrokerHealth::from_metadata(&metadata, 42, 3, true);

    assert_eq!(health.pid, 42);
    assert_eq!(health.active_requests, 3);
    assert_eq!(health.persistence_role, "owner");
    assert_eq!(health.current_profile, "work");
    assert_eq!(health.executable_sha256.as_deref(), Some("abc123"));
    let payload = serde_json::to_value(&health).unwrap();
    assert_eq!(
        payload,
        serde_json::json!({
            "pid": 42,
            "started_at": 100,
            "current_profile": "work",
            "include_code_review": true,
            "active_requests": 3,
            "instance_id": "broker-token",
            "persistence_role": "owner",
            "prodex_version": "0.7.0",
            "executable_path": "/tmp/prodex",
            "executable_sha256": "abc123"
        })
    );
    let serialized = payload.to_string();
    let debug = format!("{metadata:?}");
    assert!(!serialized.contains("admin-token"));
    assert!(!serialized.contains("admin_token"));
    assert!(!debug.contains("admin-token"));
}

#[test]
fn registry_backup_payload_snapshot_contains_metadata_only() {
    let payload = serde_json::to_value(test_registry()).unwrap();
    assert_eq!(
        payload,
        serde_json::json!({
            "pid": 42,
            "listen_addr": "127.0.0.1:4567",
            "started_at": 100,
            "upstream_base_url": "https://upstream.example",
            "include_code_review": true,
            "upstream_no_proxy": false,
            "smart_context_enabled": false,
            "current_profile": "work",
            "instance_id": "broker-token",
            "prodex_version": "0.7.0",
            "executable_path": "/tmp/prodex",
            "executable_sha256": "abc123",
            "openai_mount_path": "/backend-api/prodex"
        })
    );
    let serialized = payload.to_string();

    assert!(!serialized.contains("admin-token"));
    assert!(!serialized.contains("admin_token"));
    assert!(!serialized.contains("instance_token"));
    assert!(serialized.contains("broker-token"));
}

#[test]
fn legacy_registry_secret_fields_are_detected() {
    assert!(
        runtime_broker_registry_contains_legacy_secrets(br#"{"admin_token":"secret"}"#).unwrap()
    );
    assert!(
        runtime_broker_registry_contains_legacy_secrets(br#"{"instance_token":"secret"}"#).unwrap()
    );
    assert!(
        runtime_broker_registry_contains_legacy_secrets(br#"{"adm\u0069n_token":"secret"}"#)
            .unwrap()
    );
    assert!(
        !runtime_broker_registry_contains_legacy_secrets(br#"{"instance_id":"public"}"#).unwrap()
    );
    assert!(
        !runtime_broker_registry_contains_legacy_secrets(
            br#"{"current_profile":"contains \"admin_token\""}"#
        )
        .unwrap()
    );
    assert!(
        !runtime_broker_registry_contains_legacy_secrets(br#"{"nested":{"admin_token":"secret"}}"#)
            .unwrap()
    );
    assert!(
        runtime_broker_registry_contains_legacy_secrets(br#"{"admin_token":"truncated""#).is_err()
    );
}

#[test]
fn registry_reuse_decision_requires_launch_match_and_matching_health() {
    let registry = test_registry();
    let launch_config = RuntimeBrokerLaunchConfig {
        upstream_base_url: "https://upstream.example",
        include_code_review: true,
        upstream_no_proxy: false,
        smart_context_enabled: false,
    };
    let health = RuntimeBrokerHealth {
        pid: registry.pid,
        started_at: registry.started_at,
        current_profile: registry.current_profile.clone(),
        include_code_review: registry.include_code_review,
        active_requests: 0,
        instance_id: registry.instance_id.clone(),
        persistence_role: "owner".to_string(),
        prodex_version: registry.prodex_version.clone(),
        executable_path: registry.executable_path.clone(),
        executable_sha256: registry.executable_sha256.clone(),
    };

    assert_eq!(
        runtime_broker_registry_reuse_decision(&registry, Some(&health), launch_config),
        RuntimeBrokerRegistryReuseDecision::Reuse
    );
    let mut mismatched_health = health.clone();
    mismatched_health.instance_id = "Broker-token".to_string();
    assert_eq!(
        runtime_broker_registry_reuse_decision(&registry, Some(&mismatched_health), launch_config),
        RuntimeBrokerRegistryReuseDecision::MissingMatchingHealth
    );
    assert_eq!(
        runtime_broker_registry_reuse_decision(&registry, None, launch_config),
        RuntimeBrokerRegistryReuseDecision::MissingMatchingHealth
    );
    assert_eq!(
        runtime_broker_registry_reuse_decision(
            &registry,
            Some(&health),
            RuntimeBrokerLaunchConfig {
                upstream_base_url: "https://other.example",
                include_code_review: true,
                upstream_no_proxy: false,
                smart_context_enabled: false,
            },
        ),
        RuntimeBrokerRegistryReuseDecision::LaunchConfigMismatch
    );
    assert_eq!(
        runtime_broker_registry_reuse_decision(
            &registry,
            Some(&health),
            RuntimeBrokerLaunchConfig {
                upstream_base_url: "https://upstream.example",
                include_code_review: true,
                upstream_no_proxy: false,
                smart_context_enabled: true,
            },
        ),
        RuntimeBrokerRegistryReuseDecision::LaunchConfigMismatch
    );
}
