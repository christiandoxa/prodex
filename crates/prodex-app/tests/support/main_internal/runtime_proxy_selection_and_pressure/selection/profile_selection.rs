use super::*;

#[path = "profile_selection/commands.rs"]
mod commands;

#[test]
fn runtime_probe_refresh_wait_spans_multiple_short_slices_until_progress() {
    let probe_refresh = RuntimeProbeRefreshTestGuard::new();
    let observed_revision = probe_refresh.observed_revision();
    let notify = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(30));
        note_runtime_probe_refresh_progress();
    });

    assert!(
        wait_for_runtime_probe_refresh_progress(
            std::time::Duration::from_millis(200),
            std::time::Duration::from_millis(5),
            observed_revision,
        ),
        "probe refresh wait should survive several short timeout slices before progress"
    );
    notify.join().expect("probe refresh notifier should join");
}

fn selection_trace(
    shared: &RuntimeRotationProxyShared,
) -> runtime_proxy_crate::RuntimeRouteDecisionTrace {
    runtime_proxy_flush_logs_for_path(&shared.log_path).expect("runtime log should flush");
    let log = read_runtime_proxy_test_log(&shared.log_path);
    let mut traces = log.lines().filter(|line| line.contains(" route_decision "));
    let trace_line = traces
        .next()
        .expect("selection should emit a route decision trace");
    assert!(traces.next().is_none(), "selection should emit one trace");
    let trace_json = runtime_proxy_crate::runtime_proxy_log_fields(trace_line)
        .remove("trace")
        .expect("route decision trace should contain typed JSON");
    serde_json::from_str(&trace_json).expect("route decision trace should be valid")
}

#[test]
fn selection_applies_route_scoped_affinity_conflict_policy() {
    for (
        route_kind,
        turn_state_profile,
        session_profile,
        previous_response_id,
        expected_selected,
        expected_outcome,
    ) in [
        (
            RuntimeRouteKind::Responses,
            Some("second"),
            None,
            None,
            None,
            runtime_proxy_crate::RuntimeRouteDecisionTerminalOutcome::AffinityExhausted,
        ),
        (
            RuntimeRouteKind::Compact,
            None,
            Some("second"),
            None,
            None,
            runtime_proxy_crate::RuntimeRouteDecisionTerminalOutcome::AffinityExhausted,
        ),
        (
            RuntimeRouteKind::Responses,
            None,
            Some("second"),
            Some("resp-pinned"),
            Some("main"),
            runtime_proxy_crate::RuntimeRouteDecisionTerminalOutcome::Selected,
        ),
    ] {
        let temp_dir = TestDir::isolated();
        let bindings = previous_response_id.map_or_else(BTreeMap::new, |id| {
            BTreeMap::from([(
                id.to_string(),
                ResponseProfileBinding {
                    binding_identity: None,
                    profile_name: "main".to_string(),
                    bound_at: Local::now().timestamp(),
                },
            )])
        });
        let shared = runtime_shared_for_affinity_selection(&temp_dir, bindings);
        let selected = select_runtime_response_candidate_for_route(
            &shared,
            RuntimeResponseCandidateSelection {
                pinned_profile: Some("main"),
                previous_response_id,
                turn_state_profile,
                session_profile,
                ..RuntimeResponseCandidateSelection::fresh(&BTreeSet::new(), route_kind)
            },
        )
        .expect("selection should succeed without an executable owner");

        assert_eq!(selected.as_deref(), expected_selected);
        assert_eq!(
            selection_trace(&shared).terminal_outcome,
            expected_outcome,
            "{route_kind:?} affinity selection had the wrong terminal outcome"
        );
    }
}

#[test]
fn soft_session_affinity_rejects_route_selection_backoff_with_mojo_plan() {
    const { assert!(prodex_mojo_core::MOJO_ACTIVE) }

    for route in [RuntimeRouteKind::Responses, RuntimeRouteKind::Websocket] {
        let temp_dir = TestDir::isolated();
        let shared = runtime_shared_for_affinity_selection(&temp_dir, BTreeMap::new());
        shared
            .runtime
            .lock()
            .expect("runtime lock should succeed")
            .profile_probe_cache
            .get_mut("main")
            .expect("main probe should exist")
            .result = Ok(usage_with_main_windows(80, 18_000, 80, 604_800));
        apply_local_selection_penalties(&shared, "main", route);

        let selected = select_runtime_response_candidate_for_route(
            &shared,
            RuntimeResponseCandidateSelection {
                session_profile: Some("main"),
                ..RuntimeResponseCandidateSelection::fresh(&BTreeSet::new(), route)
            },
        )
        .expect("selection should succeed");

        assert_eq!(selected.as_deref(), Some("second"), "{route:?}");
    }
}

#[test]
fn hard_affinity_ignores_local_selection_penalties() {
    for (route, strict, previous_response, turn_state, session) in [
        (RuntimeRouteKind::Responses, Some("main"), None, None, None),
        (
            RuntimeRouteKind::Responses,
            None,
            Some("resp-bound"),
            None,
            None,
        ),
        (RuntimeRouteKind::Responses, None, None, Some("main"), None),
        (RuntimeRouteKind::Compact, None, None, None, Some("main")),
    ] {
        let temp_dir = TestDir::isolated();
        let bindings = BTreeMap::from([(
            "resp-bound".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: Local::now().timestamp(),
            },
        )]);
        let shared = runtime_shared_for_affinity_selection(&temp_dir, bindings);
        apply_local_selection_penalties(&shared, "main", route);

        let selected = select_runtime_response_candidate_for_route(
            &shared,
            RuntimeResponseCandidateSelection {
                strict_affinity_profile: strict,
                pinned_profile: previous_response.map(|_| "main"),
                previous_response_id: previous_response,
                turn_state_profile: turn_state,
                session_profile: session,
                ..RuntimeResponseCandidateSelection::fresh(&BTreeSet::new(), route)
            },
        )
        .expect("selection should succeed");

        assert_eq!(selected.as_deref(), Some("main"), "{route:?}");
        let trace = selection_trace(&shared);
        assert_eq!(
            trace.terminal_outcome,
            runtime_proxy_crate::RuntimeRouteDecisionTerminalOutcome::Selected
        );
        assert_eq!(trace.selected_candidate.as_deref(), Some("main"));
    }
}

#[test]
fn previous_response_owner_discovery_fails_closed_when_owner_is_unusable() {
    for owner in ["missing", "main"] {
        let temp_dir = TestDir::isolated();
        let now = Local::now().timestamp();
        let bindings = BTreeMap::from([(
            "resp-bound".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: owner.to_string(),
                bound_at: now,
            },
        )]);
        let shared = runtime_shared_for_affinity_selection(&temp_dir, bindings);
        {
            let mut runtime = shared.runtime.lock().expect("runtime lock should succeed");
            runtime.upstream_base_url = "http://127.0.0.1:1/backend-api".to_string();
            runtime.profile_health.insert(
                runtime_profile_auth_failure_key("main"),
                RuntimeProfileHealth {
                    score: 1,
                    updated_at: now,
                },
            );
        }

        let selected = select_runtime_response_candidate_for_route(
            &shared,
            RuntimeResponseCandidateSelection {
                discover_previous_response_owner: true,
                previous_response_id: Some("resp-bound"),
                ..RuntimeResponseCandidateSelection::fresh(
                    &BTreeSet::new(),
                    RuntimeRouteKind::Responses,
                )
            },
        )
        .expect("owner discovery should succeed");
        assert_eq!(selected, None, "{owner}");
    }
}

#[test]
fn response_binding_validates_only_the_requested_continuation_identity() {
    let temp_dir = TestDir::isolated();
    let shared = runtime_shared_for_affinity_selection(&temp_dir, BTreeMap::new());
    let now = Local::now().timestamp();
    {
        let mut runtime = shared.runtime.lock().expect("runtime lock should succeed");
        let current = runtime_profile_binding_identity(&runtime, "main").unwrap();
        let stale = prodex_provider_core::RuntimeProviderBindingIdentity::from_profile(
            prodex_provider_core::ProviderId::OpenAi,
            "main",
            "https://stale.example.com/v1",
        )
        .unwrap();
        runtime.state.response_profile_bindings.extend(
            [("resp-current", current), ("resp-stale", stale)].map(|(id, identity)| {
                (
                    id.to_string(),
                    ResponseProfileBinding {
                        binding_identity: Some(identity),
                        profile_name: "main".to_string(),
                        bound_at: now,
                    },
                )
            }),
        );
    }

    let route = RuntimeRouteKind::Responses;
    for (id, owner) in [
        ("resp-current", "main"),
        (
            "resp-stale",
            prodex_runtime_state::RUNTIME_HARD_BINDING_CONFLICT_PROFILE,
        ),
    ] {
        assert_eq!(
            runtime_response_bound_profile(&shared, id, route)
                .unwrap()
                .as_deref(),
            Some(owner)
        );
    }
}

#[test]
fn quota_rejected_soft_affinity_leaves_the_half_open_probe_available() {
    let temp_dir = TestDir::isolated();
    let shared = runtime_shared_for_affinity_selection(&temp_dir, BTreeMap::new());
    let now = Local::now().timestamp();
    let route = RuntimeRouteKind::Responses;
    let circuit_key = runtime_profile_route_circuit_key("main", route);
    {
        let mut runtime = shared.runtime.lock().expect("runtime lock should succeed");
        runtime
            .profile_route_circuit_open_until
            .insert(circuit_key.clone(), now - 1);
        runtime.profile_health.insert(
            runtime_profile_route_circuit_health_key(&circuit_key),
            RuntimeProfileHealth {
                score: runtime_proxy_crate::RUNTIME_PROFILE_CIRCUIT_OPEN_THRESHOLD,
                updated_at: now,
            },
        );
    }

    let selected = select_runtime_response_candidate_for_route(
        &shared,
        RuntimeResponseCandidateSelection {
            pinned_profile: Some("main"),
            previous_response_id: Some("resp-unbound"),
            ..RuntimeResponseCandidateSelection::fresh(&BTreeSet::new(), route)
        },
    )
    .expect("selection should succeed");

    assert_eq!(selected.as_deref(), Some("second"));
    assert_eq!(
        shared
            .runtime
            .lock()
            .expect("runtime lock should succeed")
            .profile_route_circuit_open_until
            .get(&circuit_key),
        Some(&(now - 1))
    );
}

#[test]
fn selection_trace_reports_open_circuit_and_empty_pool() {
    let route = RuntimeRouteKind::Responses;
    for (excluded, expected) in [
        (BTreeSet::new(), Some("second".to_string())),
        (
            BTreeSet::from(["main".to_string(), "second".to_string()]),
            None,
        ),
    ] {
        let temp_dir = TestDir::isolated();
        let shared = runtime_shared_for_affinity_selection(&temp_dir, BTreeMap::new());
        shared
            .runtime
            .lock()
            .expect("runtime lock should succeed")
            .profile_route_circuit_open_until
            .insert(
                runtime_profile_route_circuit_key("main", route),
                Local::now().timestamp() + 60,
            );

        let selected = select_runtime_response_candidate_for_route(
            &shared,
            RuntimeResponseCandidateSelection::fresh(&excluded, route),
        )
        .expect("selection should succeed");
        assert_eq!(selected, expected);

        let trace = selection_trace(&shared);
        assert_eq!(trace.selected_candidate, expected);
        if expected.is_some() {
            assert_eq!(
                trace.terminal_outcome,
                runtime_proxy_crate::RuntimeRouteDecisionTerminalOutcome::Selected
            );
            let log = read_runtime_proxy_test_log(&shared.log_path);
            assert!(
                log.lines().any(|line| {
                    line.contains(" selection_skip_current ")
                        && line.contains("reason=route_circuit_open")
                }),
                "{log}"
            );
        } else {
            assert_eq!(
                trace.terminal_outcome,
                runtime_proxy_crate::RuntimeRouteDecisionTerminalOutcome::NoCandidate
            );
        }
    }
}
