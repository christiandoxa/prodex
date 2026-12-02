use crate::diagnosis::runtime_doctor_finalize_summary;
use crate::{
    RuntimeDoctorProfileSummary, RuntimeDoctorRouteProfileEvent, RuntimeDoctorRouteSummary,
    RuntimeDoctorSummary, runtime_doctor_fields_for_summary,
};
use std::collections::BTreeMap;
use std::path::Path;

#[test]
fn runtime_doctor_top_facet_preserves_count_and_lexical_ties() {
    let summary = RuntimeDoctorSummary {
        facet_counts: BTreeMap::from([(
            "reason".to_string(),
            BTreeMap::from([
                ("alpha".to_string(), 2),
                ("é".to_string(), 2),
                ("highest".to_string(), 3),
            ]),
        )]),
        ..RuntimeDoctorSummary::default()
    };
    assert_eq!(
        crate::diagnosis::runtime_doctor_top_facet(&summary, "reason").as_deref(),
        Some("highest (3)")
    );

    let tie = RuntimeDoctorSummary {
        facet_counts: BTreeMap::from([(
            "reason".to_string(),
            BTreeMap::from([("alpha".to_string(), 2), ("é".to_string(), 2)]),
        )]),
        ..RuntimeDoctorSummary::default()
    };
    assert_eq!(
        crate::diagnosis::runtime_doctor_top_facet(&tie, "reason").as_deref(),
        Some("é (2)")
    );
}

#[test]
fn runtime_doctor_top_facet_retains_the_display_value_bound() {
    let summary = RuntimeDoctorSummary {
        facet_counts: BTreeMap::from([(
            "reason".to_string(),
            BTreeMap::from([
                ("a".repeat(4 * 1024 * 1024), 2),
                ("b".repeat(4 * 1024 * 1024 + 1), 3),
                ("normal".to_string(), 1),
            ]),
        )]),
        ..RuntimeDoctorSummary::default()
    };
    let top = crate::diagnosis::runtime_doctor_top_facet(&summary, "reason").unwrap();
    assert_eq!(top.len(), 4 * 1024 * 1024 + " (2)".len());
    assert!(top.ends_with(" (2)"));
}

#[test]
fn runtime_doctor_report_fields_preserve_optional_order_and_jobs_precedence() {
    let summary = RuntimeDoctorSummary {
        marker_counts: BTreeMap::from([
            ("previous_response_fresh_fallback".to_string(), 1),
            ("compact_final_failure".to_string(), 1),
            ("selection_skip_sync_probe".to_string(), 1),
            ("profile_probe_refresh_backpressure".to_string(), 1),
        ]),
        marker_last_fields: BTreeMap::from([
            (
                "compact_final_failure".to_string(),
                BTreeMap::from([
                    ("exit".to_string(), "candidate_exhausted".to_string()),
                    ("reason".to_string(), "quota".to_string()),
                    ("last_failure".to_string(), "quota".to_string()),
                ]),
            ),
            (
                "selection_skip_sync_probe".to_string(),
                BTreeMap::from([
                    ("cold_start_jobs".to_string(), "3".to_string()),
                    ("cold_start_profiles".to_string(), "9".to_string()),
                ]),
            ),
            (
                "profile_probe_refresh_backpressure".to_string(),
                BTreeMap::from([("profile".to_string(), "second".to_string())]),
            ),
        ]),
        facet_counts: BTreeMap::from([(
            "reason".to_string(),
            BTreeMap::from([("quota".to_string(), 2)]),
        )]),
        ..RuntimeDoctorSummary::default()
    };
    let fields = runtime_doctor_fields_for_summary(&summary, Path::new("/tmp/pointer"));
    let optional = fields
        .iter()
        .skip(13)
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        optional,
        vec![
            ("Legacy prev recovery", "1"),
            ("Compact final", "1"),
            ("Compact exit", "candidate_exhausted"),
            ("Compact reason", "quota"),
            ("Compact last fail", "quota"),
            ("Sync-probe deferred", "3 job(s)"),
            ("Probe pressure profile", "second"),
            ("Hot reason", "quota (2)"),
        ],
    );
}

#[test]
fn runtime_doctor_report_fields_preserve_default_rows_and_list_limit() {
    let data = ["", "東京", "duplicate", "duplicate", "fifth", "omitted"];
    let summary = RuntimeDoctorSummary {
        pointer_exists: true,
        diagnosis: "quote\"slash\\line\n\0".to_owned(),
        degraded_routes: data.map(str::to_owned).into(),
        ..RuntimeDoctorSummary::default()
    };
    let fields = runtime_doctor_fields_for_summary(&summary, Path::new("fixture"));
    assert_eq!(
        fields
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        [
            "Log pointer",
            "Latest log",
            "Log sample",
            "Diagnosis",
            "Selection pressure",
            "Transport pressure",
            "Persistence pressure",
            "Quota freshness pressure",
            "Profiles",
            "Binding state",
            "Degraded routes",
            "Suspect continuations",
            "Runtime brokers",
        ]
    );
    assert_eq!(fields[0].1, "fixture (exists)");
    assert_eq!(fields[1].1, "- (missing)");
    assert_eq!(fields[2].1, "0 lines");
    assert_eq!(fields[3].1, summary.diagnosis);
    assert_eq!(fields[10].1, "; 東京; duplicate; duplicate; fifth");
    assert_eq!(fields[11].1, "-");
    assert_eq!(fields[12].1, "-");
}

#[test]
fn runtime_doctor_report_fields_distinguish_empty_and_absent_deferred_counts() {
    let marker = "selection_skip_sync_probe";
    for (jobs, profiles, expected) in [
        (Some(""), Some("2"), " job(s)"),
        (None, Some("2"), "2 profile(s)"),
        (None, None, "-"),
    ] {
        let fields = [("cold_start_jobs", jobs), ("cold_start_profiles", profiles)]
            .into_iter()
            .filter_map(|(key, value)| Some((key.to_owned(), value?.to_owned())))
            .collect();
        let summary = RuntimeDoctorSummary {
            marker_counts: BTreeMap::from([(marker.to_owned(), 1)]),
            marker_last_fields: BTreeMap::from([(marker.to_owned(), fields)]),
            ..RuntimeDoctorSummary::default()
        };
        let report = runtime_doctor_fields_for_summary(&summary, Path::new("fixture"));
        assert_eq!(
            report[13..],
            [("Sync-probe deferred".to_owned(), expected.to_owned())]
        );
    }
}

#[test]
fn runtime_doctor_finalize_summary_uses_broker_artifact_diagnosis() {
    let mut summary = RuntimeDoctorSummary {
            pointer_exists: true,
            log_exists: true,
            line_count: 1,
            runtime_broker_identities: vec![
                "broker_key=broker-a pid=123 listen_addr=127.0.0.1:1234 status=dead_pid mismatch=none version=0.1.0 path=/opt/prodex sha256=abc123 source=registry stale_leases=2"
                    .to_string(),
            ],
            ..RuntimeDoctorSummary::default()
        };

    runtime_doctor_finalize_summary(&mut summary);

    assert!(summary.diagnosis.contains("broker-a") && summary.diagnosis.contains("dead pid 123"));
    assert!(summary.diagnosis.contains("prodex cleanup"));
}

#[test]
fn runtime_doctor_guidance_uses_the_latest_fields_from_each_pressure_marker() {
    for (marker, fields, expected) in [
        (
            "runtime_proxy_active_limit_reached",
            &[("active", "12"), ("limit", "12")][..],
            "Latest load: 12/12.",
        ),
        (
            "profile_inflight_saturated",
            &[("profile", "main"), ("hard_limit", "8")],
            "Wait for in-flight work on profile main to drop below hard limit 8",
        ),
        (
            "selection_skip_sync_probe",
            &[
                ("route", "responses"),
                ("reason", "pressure_mode"),
                ("cold_start_profiles", "2"),
            ],
            "pressure mode (pressure_mode) deferred 2 cold-start profile(s)",
        ),
        (
            "compact_final_failure",
            &[
                ("exit", "candidate_exhausted"),
                ("reason", "quota"),
                ("profile", "main"),
            ],
            "Inspect compact budget and candidate-exhausted markers on profile main",
        ),
        (
            "previous_response_fresh_fallback_blocked",
            &[
                ("reason", "previous_response_not_found"),
                ("request_shape", "session_replayable"),
            ],
            "session-scoped previous_response_id continuation failed closed",
        ),
    ] {
        let mut summary = RuntimeDoctorSummary {
            pointer_exists: true,
            log_exists: true,
            line_count: 1,
            marker_counts: [(marker.to_string(), 1)].into(),
            marker_last_fields: [(
                marker.to_string(),
                fields
                    .iter()
                    .map(|(key, value)| (key.to_string(), value.to_string()))
                    .collect(),
            )]
            .into(),
            ..RuntimeDoctorSummary::default()
        };

        runtime_doctor_finalize_summary(&mut summary);

        assert!(
            summary.diagnosis.contains(expected),
            "{marker}: {}",
            summary.diagnosis
        );
        if marker == "selection_skip_sync_probe" {
            assert_eq!(summary.selection_pressure, "elevated");
            assert_eq!(summary.quota_freshness_pressure, "stale_risk");
        }
    }
}

#[test]
fn runtime_doctor_failure_diagnosis_overrides_routine_selection_markers() {
    for (marker, expected) in [
        (
            "precommit_budget_exhausted",
            "candidate selection exhausted before commit",
        ),
        ("stream_read_error", "stream read failure"),
        ("state_save_error", "state save failures"),
    ] {
        let mut summary = RuntimeDoctorSummary {
            pointer_exists: true,
            log_exists: true,
            line_count: 2,
            marker_counts: [("selection_pick", 1), (marker, 1)]
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
            ..RuntimeDoctorSummary::default()
        };

        runtime_doctor_finalize_summary(&mut summary);

        assert!(
            summary.diagnosis.to_ascii_lowercase().contains(expected),
            "{marker} should outrank routine selection: {}",
            summary.diagnosis
        );
    }
}

#[test]
fn runtime_doctor_diagnosis_preserves_missing_field_defaults() {
    for (marker, expected) in [
        (
            "runtime_proxy_lane_limit_reached",
            "Recent per-lane admission limit was triggered on unknown. Next step: Inspect repeated lane=unknown markers and trim bursty unknown traffic if it is starving responses.",
        ),
        (
            "compact_precommit_budget_exhausted",
            "Recent compact exit paths were logged: precommit_budget=1.",
        ),
        (
            "local_rewrite_provider_model_fallback",
            "Recent provider model fallback was used before commit (- -> -).",
        ),
        (
            "local_rewrite_gemini_compact_fallback",
            "Recent Gemini semantic compact failed before commit, so Prodex preserved continuity with the bounded local fallback. Latest reason: unknown.",
        ),
        (
            "local_rewrite_gemini_live_sidecar_accept_error",
            "No recent overload or stream-failure markers were detected in the sampled runtime tail.",
        ),
    ] {
        let mut summary = RuntimeDoctorSummary {
            pointer_exists: true,
            log_exists: true,
            line_count: 1,
            marker_counts: [(marker.to_string(), 1)].into(),
            ..RuntimeDoctorSummary::default()
        };
        runtime_doctor_finalize_summary(&mut summary);
        assert_eq!(summary.diagnosis, expected, "marker: {marker}");
    }
}

#[test]
fn runtime_doctor_diagnosis_uses_summary_warning_and_provider_fields() {
    let mut warning = RuntimeDoctorSummary {
        pointer_exists: true,
        log_exists: true,
        line_count: 1,
        compat_warning_count: 1,
        top_client: Some("client".to_string()),
        top_client_family: Some("family".to_string()),
        top_compat_warning: Some("warning".to_string()),
        ..RuntimeDoctorSummary::default()
    };
    runtime_doctor_finalize_summary(&mut warning);
    assert_eq!(
        warning.diagnosis,
        "Recent compatibility warnings were observed for client: warning."
    );

    let mut provider = RuntimeDoctorSummary {
        pointer_exists: true,
        log_exists: true,
        line_count: 1,
        marker_counts: [("local_rewrite_provider_model_fallback".to_string(), 1)].into(),
        marker_last_fields: [(
            "local_rewrite_provider_model_fallback".to_string(),
            [
                ("provider".to_string(), "gemini".to_string()),
                ("from_model".to_string(), "model-a".to_string()),
                ("to_model".to_string(), "model-b".to_string()),
            ]
            .into(),
        )]
        .into(),
        ..RuntimeDoctorSummary::default()
    };
    runtime_doctor_finalize_summary(&mut provider);
    assert_eq!(
        provider.diagnosis,
        "Recent gemini model fallback was used before commit (model-a -> model-b)."
    );
}

#[test]
fn runtime_doctor_diagnosis_aggregates_compact_exit_alias_counts_in_stable_order() {
    let mut summary = RuntimeDoctorSummary {
        pointer_exists: true,
        log_exists: true,
        line_count: 4,
        marker_counts: [
            ("compact_candidate_exhausted".to_string(), 1),
            ("compact_exit_candidate_exhausted".to_string(), 1),
            ("compact_exit_precommit_budget_exhausted".to_string(), 1),
        ]
        .into(),
        ..RuntimeDoctorSummary::default()
    };

    runtime_doctor_finalize_summary(&mut summary);

    assert_eq!(
        summary.diagnosis,
        "Recent compact exit paths were logged: candidate_exhausted=2, precommit_budget=1."
    );
}

#[test]
fn runtime_doctor_route_health_caller_preserves_kernel_grouping_order_and_sentinels() {
    let mut summary = RuntimeDoctorSummary {
        pointer_exists: true,
        log_exists: true,
        line_count: 7,
        route_profile_events: vec![
            RuntimeDoctorRouteProfileEvent {
                profile: Some("beta".to_string()),
                route: Some("responses".to_string()),
                marker: "profile_health".to_string(),
                action: "health".to_string(),
                detail: "reason=first".to_string(),
                ..RuntimeDoctorRouteProfileEvent::default()
            },
            RuntimeDoctorRouteProfileEvent {
                profile: Some("alpha".to_string()),
                route: Some("responses".to_string()),
                marker: "profile_health".to_string(),
                action: "health".to_string(),
                detail: "reason=first".to_string(),
                ..RuntimeDoctorRouteProfileEvent::default()
            },
            RuntimeDoctorRouteProfileEvent {
                profile: Some("beta".to_string()),
                route: Some("responses".to_string()),
                marker: "profile_transport_failure".to_string(),
                action: "transport_failure".to_string(),
                detail: "reason=latest".to_string(),
                ..RuntimeDoctorRouteProfileEvent::default()
            },
            RuntimeDoctorRouteProfileEvent {
                profile: Some("alpha".to_string()),
                route: Some("responses".to_string()),
                marker: "profile_health".to_string(),
                action: "health".to_string(),
                detail: "reason=latest".to_string(),
                ..RuntimeDoctorRouteProfileEvent::default()
            },
            RuntimeDoctorRouteProfileEvent {
                profile: Some("gamma".to_string()),
                route: Some("standard".to_string()),
                marker: "profile_health".to_string(),
                action: "health".to_string(),
                detail: "reason=only".to_string(),
                ..RuntimeDoctorRouteProfileEvent::default()
            },
            RuntimeDoctorRouteProfileEvent {
                route: Some("responses".to_string()),
                marker: "profile_health".to_string(),
                action: "health".to_string(),
                detail: "reason=missing_profile".to_string(),
                ..RuntimeDoctorRouteProfileEvent::default()
            },
            RuntimeDoctorRouteProfileEvent {
                profile: Some("omega".to_string()),
                marker: "profile_health".to_string(),
                action: "health".to_string(),
                detail: "reason=missing_route".to_string(),
                ..RuntimeDoctorRouteProfileEvent::default()
            },
        ],
        marker_last_fields: [(
            "profile_health".to_string(),
            [
                ("profile".to_string(), "alpha".to_string()),
                ("route".to_string(), "responses".to_string()),
                ("score".to_string(), "42".to_string()),
                ("reason".to_string(), "marker_reason".to_string()),
            ]
            .into(),
        )]
        .into(),
        profiles: vec![RuntimeDoctorProfileSummary {
            profile: "alpha".to_string(),
            routes: vec![
                RuntimeDoctorRouteSummary {
                    route: "responses".to_string(),
                    health_score: 7,
                    circuit_state: "closed".to_string(),
                    ..RuntimeDoctorRouteSummary::default()
                },
                RuntimeDoctorRouteSummary {
                    route: "compact".to_string(),
                    health_score: 3,
                    circuit_state: "half_open".to_string(),
                    ..RuntimeDoctorRouteSummary::default()
                },
            ],
            ..RuntimeDoctorProfileSummary::default()
        }],
        ..RuntimeDoctorSummary::default()
    };

    runtime_doctor_finalize_summary(&mut summary);

    assert_eq!(
        summary
            .route_health
            .iter()
            .map(|route| (
                route.profile.as_str(),
                route.route.as_str(),
                route.event_count
            ))
            .collect::<Vec<_>>(),
        vec![
            ("alpha", "responses", 2),
            ("beta", "responses", 2),
            ("gamma", "standard", 1),
            ("omega", "unknown", 1),
            ("unknown", "responses", 1),
            ("alpha", "compact", 0),
        ]
    );
    assert_eq!(summary.route_health[0].health_score, Some(42));
    assert_eq!(
        summary.route_health[0].latest_reason.as_deref(),
        Some("latest")
    );
    assert_eq!(
        summary.route_health[0].health_reason.as_deref(),
        Some("marker_reason")
    );
    assert_eq!(
        summary.route_health[5].circuit_state.as_deref(),
        Some("half_open")
    );
}

#[test]
fn runtime_doctor_route_health_keeps_latest_reason_when_newer_event_has_none() {
    let mut summary = RuntimeDoctorSummary {
        route_profile_events: vec![
            RuntimeDoctorRouteProfileEvent {
                profile: Some("alpha".to_string()),
                route: Some("responses".to_string()),
                detail: "reason=transport_timeout".to_string(),
                ..RuntimeDoctorRouteProfileEvent::default()
            },
            RuntimeDoctorRouteProfileEvent {
                profile: Some("alpha".to_string()),
                route: Some("responses".to_string()),
                marker: "profile_transport_failure".to_string(),
                ..RuntimeDoctorRouteProfileEvent::default()
            },
        ],
        ..RuntimeDoctorSummary::default()
    };

    runtime_doctor_finalize_summary(&mut summary);

    assert_eq!(summary.route_health.len(), 1);
    assert_eq!(summary.route_health[0].event_count, 2);
    assert_eq!(
        summary.route_health[0].latest_marker.as_deref(),
        Some("profile_transport_failure")
    );
    assert_eq!(
        summary.route_health[0].latest_reason.as_deref(),
        Some("transport_timeout")
    );
}
