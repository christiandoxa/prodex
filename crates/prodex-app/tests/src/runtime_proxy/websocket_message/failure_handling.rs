use super::super::test_support::{
    read_runtime_websocket_text, test_runtime_local_websocket_pair, test_runtime_shared,
    test_runtime_websocket_flow,
};
use super::*;
use crate::read_runtime_proxy_test_log;

fn ready_usage() -> prodex_quota::UsageResponse {
    let now = chrono::Local::now().timestamp();
    prodex_quota::UsageResponse {
        email: None,
        plan_type: Some("plus".to_string()),
        rate_limit: Some(prodex_quota::WindowPair {
            allowed: None,
            limit_reached: None,
            extra: std::collections::BTreeMap::new(),
            primary_window: Some(prodex_quota::UsageWindow {
                used_percent: Some(0),
                reset_at: Some(now + 18_000),
                limit_window_seconds: Some(18_000),
            }),
            secondary_window: Some(prodex_quota::UsageWindow {
                used_percent: Some(50),
                reset_at: Some(now + 604_800),
                limit_window_seconds: Some(604_800),
            }),
        }),
        code_review_rate_limit: None,
        rate_limit_reset_credits: None,
        additional_rate_limits: Vec::new(),
    }
}

fn configure_quota_last_chance_profiles(
    shared: &mut RuntimeRotationProxyShared,
    beta_inflight: usize,
    transport_backoff: bool,
) {
    let config = std::sync::Arc::make_mut(&mut shared.runtime_config);
    config.tuning.profile_inflight_soft_limit = 4;
    config.tuning.profile_inflight_hard_limit = 8;
    let now = chrono::Local::now().timestamp();
    shared
        .lane_admission
        .set_profile_inflight("beta", beta_inflight);
    let mut runtime = shared
        .runtime
        .lock()
        .expect("runtime state should not be poisoned");
    let root = runtime.paths.root.clone();
    for name in ["alpha", "beta"] {
        runtime.state.profiles.insert(
            name.to_string(),
            prodex_state::ProfileEntry {
                codex_home: root.join(format!("{name}-home")),
                managed: true,
                email: None,
                provider: prodex_state::ProfileProvider::Openai,
            },
        );
    }
    runtime.profile_probe_cache.insert(
        "beta".to_string(),
        prodex_shared_types::RuntimeProfileProbeCacheEntry {
            checked_at: now,
            auth: prodex_quota::AuthSummary {
                label: "chatgpt".to_string(),
                quota_compatible: true,
            },
            result: Ok(ready_usage()),
        },
    );
    runtime.profile_route_circuit_open_until.insert(
        crate::runtime_proxy::runtime_profile_route_circuit_key(
            "beta",
            RuntimeRouteKind::Websocket,
        ),
        now + 60,
    );
    if transport_backoff {
        runtime.profile_transport_backoff_until.insert(
            crate::runtime_proxy::runtime_profile_transport_backoff_key(
                "beta",
                RuntimeRouteKind::Websocket,
            ),
            now + 60,
        );
    }
}

#[test]
fn quota_blocked_uses_one_last_chance_ready_profile_past_soft_load_and_circuit() {
    let _guard = acquire_test_runtime_lock();
    let mut shared = test_runtime_shared("failure-quota-last-chance");
    configure_quota_last_chance_profiles(&mut shared, 6, false);
    let (mut local_socket, _client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);
    assert_eq!(
        crate::runtime_quota_last_chance_profile_for_route(
            &shared,
            &BTreeSet::from(["alpha".to_string()]),
            RuntimeRouteKind::Websocket,
            None,
            None,
        )
        .unwrap(),
        Some("beta".to_string())
    );

    let action = flow
        .handle_candidate_quota_blocked(
            "alpha".to_string(),
            RuntimeWebsocketErrorPayload::Text(runtime_proxy_websocket_error_payload_text(
                429,
                "usage_limit_reached",
                "The usage limit has been reached.",
            )),
        )
        .expect("quota-ready circuit fallback should remain retryable");

    assert!(matches!(
        action,
        RuntimeWebsocketMessageLoopAction::Continue
    ));
    assert_eq!(flow.select_candidate().unwrap(), Some("beta".to_string()));
    assert!(flow.quota_last_chance_profile.is_none());
}

#[test]
fn quota_last_chance_bypasses_active_transport_backoff_once() {
    let _guard = acquire_test_runtime_lock();
    let mut shared = test_runtime_shared("failure-quota-last-chance-transport-backoff");
    configure_quota_last_chance_profiles(&mut shared, 6, true);
    let (mut local_socket, _client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);

    let action = flow
        .handle_candidate_quota_blocked(
            "alpha".to_string(),
            RuntimeWebsocketErrorPayload::Text(runtime_proxy_websocket_error_payload_text(
                429,
                "usage_limit_reached",
                "The usage limit has been reached.",
            )),
        )
        .expect("quota-ready transport fallback should remain retryable");

    assert!(matches!(
        action,
        RuntimeWebsocketMessageLoopAction::Continue
    ));
    assert_eq!(flow.select_candidate().unwrap(), Some("beta".to_string()));
    assert!(flow.quota_last_chance_profile.is_none());
}

#[test]
fn quota_last_chance_respects_hard_inflight_cap() {
    let _guard = acquire_test_runtime_lock();
    let mut shared = test_runtime_shared("failure-quota-last-chance-hard-cap");
    configure_quota_last_chance_profiles(&mut shared, 7, false);

    assert_eq!(
        crate::runtime_quota_last_chance_profile_for_route(
            &shared,
            &BTreeSet::from(["alpha".to_string()]),
            RuntimeRouteKind::Websocket,
            None,
            None,
        )
        .unwrap(),
        None
    );
}

#[test]
fn candidate_usage_not_included_with_ready_fallback_rotates() {
    let _guard = acquire_test_runtime_lock();
    let shared = test_runtime_shared("failure-usage-not-included");
    {
        let mut runtime = shared
            .runtime
            .lock()
            .expect("runtime state should not be poisoned");
        let root = runtime.paths.root.clone();
        for name in ["alpha", "beta"] {
            runtime.state.profiles.insert(
                name.to_string(),
                prodex_state::ProfileEntry {
                    codex_home: root.join(format!("{name}-home")),
                    managed: true,
                    email: None,
                    provider: prodex_state::ProfileProvider::Openai,
                },
            );
        }
        runtime.profile_probe_cache.insert(
            "beta".to_string(),
            prodex_shared_types::RuntimeProfileProbeCacheEntry {
                checked_at: chrono::Local::now().timestamp(),
                auth: prodex_quota::AuthSummary {
                    label: "chatgpt".to_string(),
                    quota_compatible: true,
                },
                result: Err("cached-ready-profile".to_string()),
            },
        );
    }
    let (mut local_socket, _client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);

    let action = flow
        .handle_candidate_attempt(
            RuntimeWebsocketAttempt::QuotaBlocked {
                profile_name: "alpha".to_string(),
                payload: RuntimeWebsocketErrorPayload::Text(
                    runtime_proxy_websocket_error_payload_text(
                        429,
                        "usage_not_included",
                        "Your workspace is out of credits.",
                    ),
                ),
            },
            None,
        )
        .expect("usage_not_included should rotate when another profile is ready");

    assert!(matches!(
        action,
        RuntimeWebsocketMessageLoopAction::Continue
    ));
    assert!(flow.excluded_profiles.contains("alpha"));
    assert!(matches!(
        flow.last_failure,
        Some((RuntimeUpstreamFailureResponse::Websocket(_), true))
    ));
}

#[test]
fn workspace_credit_continuation_signals_full_context_retry_when_fallback_exists() {
    let _guard = acquire_test_runtime_lock();
    let shared = test_runtime_shared("failure-workspace-credit-fresh-retry");
    {
        let mut runtime = shared
            .runtime
            .lock()
            .expect("runtime state should not be poisoned");
        let root = runtime.paths.root.clone();
        for name in ["alpha", "beta"] {
            runtime.state.profiles.insert(
                name.to_string(),
                prodex_state::ProfileEntry {
                    codex_home: root.join(format!("{name}-home")),
                    managed: true,
                    email: None,
                    provider: prodex_state::ProfileProvider::Openai,
                },
            );
        }
        runtime.profile_probe_cache.insert(
            "beta".to_string(),
            prodex_shared_types::RuntimeProfileProbeCacheEntry {
                checked_at: chrono::Local::now().timestamp(),
                auth: prodex_quota::AuthSummary {
                    label: "chatgpt".to_string(),
                    quota_compatible: true,
                },
                result: Err("cached-ready-profile".to_string()),
            },
        );
    }
    let (mut local_socket, mut client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);
    flow.request_text = r#"{"type":"response.create","previous_response_id":"resp_alpha","input":[{"type":"message","content":"again"}]}"#.to_string();
    flow.previous_response_id = Some("resp_alpha".to_string());
    flow.previous_response_fresh_fallback_shape =
        Some(RuntimePreviousResponseFreshFallbackShape::ContextDependentContinuation);
    flow.pinned_profile = Some("alpha".to_string());
    flow.bound_profile = Some("alpha".to_string());
    flow.trusted_previous_response_affinity = true;

    let action = flow
        .handle_candidate_quota_blocked(
            "alpha".to_string(),
            RuntimeWebsocketErrorPayload::Text(
                r#"{"type":"error","status_code":429,"headers":{"X-Codex-Rate-Limit-Reached-Type":"workspace_member_credits_depleted"},"error":{"type":"usage_limit_reached","message":"The usage limit has been reached"}}"#.to_string(),
            ),
        )
        .expect("workspace-credit continuation should request full-context replay");

    assert!(matches!(
        action,
        RuntimeWebsocketMessageLoopAction::Finished
    ));
    let retry = read_runtime_websocket_text(&mut client_socket);
    assert!(retry.contains("previous_response_not_found"), "{retry}");
    assert!(!retry.contains("usage limit"), "{retry}");
    assert!(!retry.contains("service_unavailable"), "{retry}");
    assert!(!flow.excluded_profiles.contains("alpha"));
    assert_eq!(flow.previous_response_id.as_deref(), Some("resp_alpha"));
    assert!(flow.pinned_profile.is_none());
    assert!(flow.bound_profile.is_none());
    assert!(flow.request_text.contains("previous_response_id"));
    assert!(flow.last_failure.is_none());
}

#[test]
fn candidate_attempt_reuse_watchdog_tripped_excludes_profile_and_continues() {
    let _guard = acquire_test_runtime_lock();
    let shared = test_runtime_shared("failure-reuse-watchdog");
    let (mut local_socket, _client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);

    let action = flow
        .handle_candidate_attempt(
            RuntimeWebsocketAttempt::ReuseWatchdogTripped {
                profile_name: "alpha".to_string(),
                event: "timeout",
            },
            None,
        )
        .expect("reuse watchdog handling should succeed");

    assert!(matches!(
        action,
        RuntimeWebsocketMessageLoopAction::Continue
    ));
    assert!(flow.excluded_profiles.contains("alpha"));
}

#[test]
fn candidate_attempt_transport_failed_excludes_profile_and_continues() {
    let _guard = acquire_test_runtime_lock();
    let shared = test_runtime_shared("failure-transport");
    let (mut local_socket, _client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);

    let action = flow
        .handle_candidate_attempt(
            RuntimeWebsocketAttempt::TransportFailed {
                profile_name: "alpha".to_string(),
                stage: "connect",
            },
            None,
        )
        .expect("transport failure handling should succeed");

    assert!(matches!(
        action,
        RuntimeWebsocketMessageLoopAction::Continue
    ));
    assert!(flow.excluded_profiles.contains("alpha"));
    assert!(matches!(
        flow.last_failure,
        Some((RuntimeUpstreamFailureResponse::Websocket(_), true))
    ));
}

#[test]
fn candidate_overloaded_releasable_affinity_rotates() {
    let _guard = acquire_test_runtime_lock();
    let shared = test_runtime_shared("failure-overloaded");
    let (mut local_socket, _client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);

    let action = flow
        .handle_overloaded(
            "alpha".to_string(),
            RuntimeWebsocketErrorPayload::Text(runtime_proxy_websocket_error_payload_text(
                503,
                "server_is_overloaded",
                "Upstream Codex backend is currently overloaded.",
            )),
            None,
        )
        .expect("overload handling should succeed");

    assert!(matches!(
        action,
        RuntimeWebsocketMessageLoopAction::Continue
    ));
    assert!(flow.excluded_profiles.contains("alpha"));
    assert!(matches!(
        flow.last_failure,
        Some((RuntimeUpstreamFailureResponse::Websocket(_), false))
    ));
    assert!(
        read_runtime_proxy_test_log(&shared.log_path)
            .contains("upstream_overloaded route=websocket profile=alpha message=")
    );
}

#[test]
fn direct_current_overload_keeps_fallback_log_and_does_not_mark_candidate_pressure() {
    let _guard = acquire_test_runtime_lock();
    let shared = test_runtime_shared("failure-direct-current-overloaded");
    let (mut local_socket, _client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);

    let action = flow
        .handle_overloaded(
            "alpha".to_string(),
            RuntimeWebsocketErrorPayload::Text(runtime_proxy_websocket_error_payload_text(
                503,
                "server_is_overloaded",
                "busy",
            )),
            Some(RuntimeWebsocketDirectCurrentFallbackReason::CandidateExhausted),
        )
        .expect("direct-current overload should remain handled");

    assert!(matches!(
        action,
        RuntimeWebsocketMessageLoopAction::Continue
    ));
    assert!(!flow.saw_overload_failure);
    assert!(
        read_runtime_proxy_test_log(&shared.log_path).contains(
            "upstream_overloaded route=websocket profile=alpha via=direct_current_profile_fallback message=busy"
        )
    );
}

#[test]
fn candidate_local_selection_blocked_releasable_affinity_rotates() {
    let _guard = acquire_test_runtime_lock();
    let shared = test_runtime_shared("failure-local-selection");
    let (mut local_socket, _client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);

    let action = flow
        .handle_local_selection_blocked(
            "alpha".to_string(),
            "quota_windows_unavailable_after_reprobe",
            None,
        )
        .expect("local selection block handling should succeed");

    assert!(matches!(
        action,
        RuntimeWebsocketMessageLoopAction::Continue
    ));
    assert!(flow.excluded_profiles.contains("alpha"));
}

#[test]
fn candidate_pre_send_quota_blocked_hard_affinity_signals_full_context_retry() {
    let _guard = acquire_test_runtime_lock();
    let mut shared = test_runtime_shared("failure-local-selection-hard-affinity");
    configure_quota_last_chance_profiles(&mut shared, 6, false);
    let (mut local_socket, mut client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);
    flow.request_text = r#"{"type":"response.create","previous_response_id":"resp_alpha","input":[{"type":"message","content":"continue"}]}"#.to_string();
    flow.previous_response_id = Some("resp_alpha".to_string());
    flow.request_session_id = Some("session-alpha".to_string());
    flow.previous_response_fresh_fallback_shape =
        Some(RuntimePreviousResponseFreshFallbackShape::ContextDependentContinuation);
    flow.request_requires_previous_response_affinity = true;
    flow.trusted_previous_response_affinity = true;
    flow.pinned_profile = Some("alpha".to_string());
    flow.bound_profile = Some("alpha".to_string());

    let action = flow
        .handle_local_selection_blocked("alpha".to_string(), "quota_exhausted_before_send", None)
        .expect("pre-send quota block should signal full-context retry");

    assert!(matches!(
        action,
        RuntimeWebsocketMessageLoopAction::Finished
    ));
    let retry = read_runtime_websocket_text(&mut client_socket);
    assert!(
        retry.contains("previous_response_not_found"),
        "hard-affinity pre-send quota block must request full-context replay: {retry}"
    );
    assert!(
        !retry.contains("service_unavailable"),
        "retryable hard-affinity quota block must not leak terminal 503: {retry}"
    );
    assert!(
        flow.bound_profile.is_none(),
        "full-context retry must release the exhausted owner binding"
    );
    assert!(
        flow.pinned_profile.is_none(),
        "full-context retry must release the exhausted pinned owner"
    );
}

#[test]
fn direct_current_pre_send_quota_blocked_hard_affinity_signals_full_context_retry() {
    let _guard = acquire_test_runtime_lock();
    let mut shared = test_runtime_shared("failure-direct-local-selection-hard-affinity");
    configure_quota_last_chance_profiles(&mut shared, 0, false);
    {
        let mut runtime = shared
            .runtime
            .lock()
            .expect("runtime state should not be poisoned");
        runtime.profile_route_circuit_open_until.remove(
            &crate::runtime_proxy::runtime_profile_route_circuit_key(
                "beta",
                RuntimeRouteKind::Websocket,
            ),
        );
    }
    let (mut local_socket, mut client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);
    flow.request_text = r#"{"type":"response.create","previous_response_id":"resp_alpha","input":[{"type":"message","content":"continue"}]}"#.to_string();
    flow.previous_response_id = Some("resp_alpha".to_string());
    flow.request_session_id = Some("session-alpha".to_string());
    flow.previous_response_fresh_fallback_shape =
        Some(RuntimePreviousResponseFreshFallbackShape::ContextDependentContinuation);
    flow.request_requires_previous_response_affinity = true;
    flow.trusted_previous_response_affinity = true;
    flow.pinned_profile = Some("alpha".to_string());
    flow.bound_profile = Some("alpha".to_string());

    let action = flow
        .handle_local_selection_blocked(
            "alpha".to_string(),
            "quota_exhausted_before_send",
            Some(RuntimeWebsocketDirectCurrentFallbackReason::PrecommitBudgetExhausted),
        )
        .expect("direct-current pre-send quota block should signal full-context retry");

    assert!(matches!(
        action,
        RuntimeWebsocketMessageLoopAction::Finished
    ));
    let retry = read_runtime_websocket_text(&mut client_socket);
    assert!(
        retry.contains("previous_response_not_found"),
        "direct-current hard-affinity pre-send quota block must request full-context replay: {retry}"
    );
    assert!(
        !retry.contains("service_unavailable"),
        "direct-current retryable quota block must not leak terminal 503: {retry}"
    );
    assert!(flow.bound_profile.is_none());
    assert!(flow.pinned_profile.is_none());
}

fn configure_hard_affinity_full_context_replay(flow: &mut RuntimeWebsocketTextMessageFlow<'_>) {
    flow.request_text = r#"{"type":"response.create","previous_response_id":"resp_alpha","input":[{"type":"message","content":"continue"}]}"#.to_string();
    flow.previous_response_id = Some("resp_alpha".to_string());
    flow.request_session_id = Some("session-alpha".to_string());
    flow.previous_response_fresh_fallback_shape =
        Some(RuntimePreviousResponseFreshFallbackShape::ContextDependentContinuation);
    flow.request_requires_previous_response_affinity = true;
    flow.trusted_previous_response_affinity = true;
    flow.pinned_profile = Some("alpha".to_string());
    flow.bound_profile = Some("alpha".to_string());
}

fn assert_full_context_retry_signal(
    action: RuntimeWebsocketMessageLoopAction,
    client_socket: &mut crate::RuntimeUpstreamWebSocket,
    flow: &RuntimeWebsocketTextMessageFlow<'_>,
) {
    assert!(matches!(
        action,
        RuntimeWebsocketMessageLoopAction::Finished
    ));
    let retry = read_runtime_websocket_text(client_socket);
    assert!(
        retry.contains("previous_response_not_found"),
        "hard-affinity retryable failure must request full-context replay: {retry}"
    );
    assert!(
        !retry.contains("service_unavailable"),
        "hard-affinity replay signal must not leak terminal 503: {retry}"
    );
    assert!(flow.bound_profile.is_none());
    assert!(flow.pinned_profile.is_none());
}

#[test]
fn candidate_overloaded_hard_affinity_signals_full_context_retry() {
    let _guard = acquire_test_runtime_lock();
    let mut shared = test_runtime_shared("failure-overloaded-hard-affinity-replay");
    configure_quota_last_chance_profiles(&mut shared, 0, false);
    let (mut local_socket, mut client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);
    configure_hard_affinity_full_context_replay(&mut flow);

    let action = flow
        .handle_overloaded(
            "alpha".to_string(),
            RuntimeWebsocketErrorPayload::Text(runtime_proxy_websocket_error_payload_text(
                503,
                "server_is_overloaded",
                "Upstream Codex backend is currently overloaded.",
            )),
            None,
        )
        .expect("hard-affinity overload should request full-context replay");

    assert_full_context_retry_signal(action, &mut client_socket, &flow);
    let log = read_runtime_proxy_test_log(&shared.log_path);
    assert!(
        log.contains("upstream_overload_full_context_retry_signal"),
        "{log}"
    );
}

#[test]
fn candidate_rate_limited_hard_affinity_signals_full_context_retry() {
    let _guard = acquire_test_runtime_lock();
    let mut shared = test_runtime_shared("failure-rate-hard-affinity-replay");
    configure_quota_last_chance_profiles(&mut shared, 0, false);
    let (mut local_socket, mut client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);
    configure_hard_affinity_full_context_replay(&mut flow);

    let action = flow
        .handle_candidate_rate_limited(
            "alpha".to_string(),
            RuntimeWebsocketErrorPayload::Text(runtime_proxy_websocket_error_payload_text(
                429,
                "rate_limit_exceeded",
                "Please try again in 1s.",
            )),
            Some(std::time::Duration::from_secs(1)),
        )
        .expect("hard-affinity rate limit should request full-context replay");

    assert_full_context_retry_signal(action, &mut client_socket, &flow);
    let log = read_runtime_proxy_test_log(&shared.log_path);
    assert!(
        log.contains("rate_limit_full_context_retry_signal"),
        "{log}"
    );
}

#[test]
fn candidate_auth_failed_hard_affinity_signals_full_context_retry() {
    let _guard = acquire_test_runtime_lock();
    let mut shared = test_runtime_shared("failure-auth-hard-affinity-replay");
    configure_quota_last_chance_profiles(&mut shared, 0, false);
    let (mut local_socket, mut client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);
    configure_hard_affinity_full_context_replay(&mut flow);

    let action = flow
        .handle_candidate_auth_failed(
            "alpha".to_string(),
            RuntimeWebsocketErrorPayload::Text(runtime_proxy_websocket_error_payload_text(
                401,
                "unauthorized",
                "Unauthorized",
            )),
        )
        .expect("hard-affinity auth failure should request full-context replay");

    assert_full_context_retry_signal(action, &mut client_socket, &flow);
    let log = read_runtime_proxy_test_log(&shared.log_path);
    assert!(
        log.contains("auth_failed_full_context_retry_signal"),
        "{log}"
    );
}

#[test]
fn candidate_transport_failed_hard_affinity_signals_full_context_retry() {
    let _guard = acquire_test_runtime_lock();
    let mut shared = test_runtime_shared("failure-transport-hard-affinity-replay");
    configure_quota_last_chance_profiles(&mut shared, 0, false);
    let (mut local_socket, mut client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);
    configure_hard_affinity_full_context_replay(&mut flow);

    let action = flow
        .handle_candidate_transport_failed("alpha".to_string(), "connect")
        .expect("hard-affinity transport failure should request full-context replay");

    assert_full_context_retry_signal(action, &mut client_socket, &flow);
    let log = read_runtime_proxy_test_log(&shared.log_path);
    assert!(
        log.contains("transport_failure_full_context_retry_signal"),
        "{log}"
    );
}

#[test]
fn candidate_overloaded_hard_affinity_without_fallback_remains_terminal() {
    let _guard = acquire_test_runtime_lock();
    let shared = test_runtime_shared("failure-overloaded-hard-affinity-terminal");
    let (mut local_socket, mut client_socket) = test_runtime_local_websocket_pair();
    let mut websocket_session = RuntimeWebsocketSessionState::default();
    let mut flow = test_runtime_websocket_flow(&mut local_socket, &shared, &mut websocket_session);
    configure_hard_affinity_full_context_replay(&mut flow);

    let action = flow
        .handle_overloaded(
            "alpha".to_string(),
            RuntimeWebsocketErrorPayload::Text(runtime_proxy_websocket_error_payload_text(
                503,
                "server_is_overloaded",
                "Upstream Codex backend is currently overloaded.",
            )),
            None,
        )
        .expect("no-fallback overload should remain terminal");

    assert!(matches!(
        action,
        RuntimeWebsocketMessageLoopAction::Finished
    ));
    let terminal = read_runtime_websocket_text(&mut client_socket);
    assert!(terminal.contains("server_is_overloaded"), "{terminal}");
    assert!(
        !terminal.contains("previous_response_not_found"),
        "{terminal}"
    );
    assert_eq!(flow.bound_profile.as_deref(), Some("alpha"));
}

#[path = "failure_handling/transport_affinity.rs"]
mod transport_affinity;

#[path = "failure_handling/quota_handoff.rs"]
mod quota_handoff;
