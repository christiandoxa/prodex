#![cfg(feature = "runtime-log-mojo")]

use prodex_runtime_doctor::{
    RuntimeDoctorProfileSummary, RuntimeDoctorRouteSummary, RuntimeDoctorSummary,
    RuntimeDoctorTuningSnapshot, diagnosis, runtime_doctor_fields_for_summary,
    runtime_doctor_json_value, runtime_doctor_json_value_with_policy_suggestions,
    summarize_runtime_log_tail,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const LANE_PRESSURE_LOG: &[u8] = include_bytes!("fixtures/runtime_doctor/lane_pressure.log");
const PERSISTENCE_BACKPRESSURE_LOG: &[u8] =
    include_bytes!("fixtures/runtime_doctor/persistence_backpressure.log");
const PREVIOUS_RESPONSE_FAIL_CLOSED_LOG: &[u8] =
    include_bytes!("fixtures/runtime_doctor/previous_response_fail_closed.log");
const ROUTE_SCOPED_PROFILE_HEALTH_LOG: &[u8] =
    include_bytes!("fixtures/runtime_doctor/route_scoped_profile_health.log");
const WEBSOCKET_CONNECT_OVERFLOW_LOG: &[u8] =
    include_bytes!("fixtures/runtime_doctor/websocket_connect_overflow.log");
const PROFILE_AUTH_RECOVERY_LOG: &[u8] =
    include_bytes!("fixtures/runtime_doctor/profile_auth_recovery.log");
const REQUEST_TIMELINE_LOG: &[u8] = include_bytes!("fixtures/runtime_doctor/request_timeline.log");

fn json_object_keys(value: &serde_json::Value) -> BTreeSet<String> {
    value
        .as_object()
        .expect("runtime doctor JSON should be an object")
        .keys()
        .cloned()
        .collect()
}

fn runtime_doctor_fixture_summary(log: &[u8]) -> RuntimeDoctorSummary {
    let mut summary = summarize_runtime_log_tail(log);
    summary.pointer_exists = true;
    summary.log_exists = true;
    summary.log_path = Some(PathBuf::from("/tmp/prodex-runtime-fixture.log"));
    diagnosis::runtime_doctor_finalize_summary(&mut summary);
    let fields = runtime_doctor_fields_for_summary(&summary, Path::new("fixture-pointer"));
    assert!(fields.contains(&("Diagnosis".to_string(), summary.diagnosis.clone())));
    summary
}

fn runtime_doctor_json_string<'a>(value: &'a serde_json::Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} should be a JSON string"))
}

#[test]
fn runtime_doctor_fixture_lane_pressure_surfaces_doctor_json() {
    let summary = runtime_doctor_fixture_summary(LANE_PRESSURE_LOG);
    let value = runtime_doctor_json_value(&summary);

    assert_eq!(summary.line_count, 2);
    assert_eq!(
        value["marker_counts"]["runtime_proxy_lane_limit_reached"],
        2
    );
    assert_eq!(
        value["marker_context_summary"][0]["marker"],
        "runtime_proxy_lane_limit_reached"
    );
    assert_eq!(value["marker_context_summary"][0]["total"], 2);
    assert_eq!(value["marker_context_summary"][0]["lanes"]["compact"], 2);
    assert_eq!(
        value["marker_last_fields"]["runtime_proxy_lane_limit_reached"]["lane"],
        "compact"
    );
    assert_eq!(
        value["marker_last_fields"]["runtime_proxy_lane_limit_reached"]["active"],
        "7"
    );
    assert_eq!(value["facet_counts"]["lane"]["compact"], 2);
    assert_eq!(value["failure_class_counts"]["admission"], 2);
    assert!(
        runtime_doctor_json_string(&value, "diagnosis")
            .contains("per-lane admission limit was triggered on compact")
    );
}

#[test]
fn runtime_doctor_json_with_policy_suggestions_exposes_machine_readable_fields() {
    let summary = runtime_doctor_fixture_summary(LANE_PRESSURE_LOG);
    let value = runtime_doctor_json_value_with_policy_suggestions(
        &summary,
        RuntimeDoctorTuningSnapshot::default(),
    );

    assert_eq!(value["policy_suggestion_count"], 1);
    assert_eq!(value["policy_suggestions"][0]["id"], "lane_pressure");
    assert_eq!(
        value["policy_suggestions"][0]["settings"][0]["section"],
        "runtime_proxy"
    );
    assert_eq!(
        value["policy_suggestions"][0]["settings"][0]["key"],
        "compact_active_limit"
    );
    assert!(
        value["policy_suggestions"][0]["snippet"]
            .as_str()
            .expect("snippet should be a string")
            .contains("[runtime_proxy]")
    );
}

#[test]
fn runtime_doctor_fixture_route_health_stays_profile_route_scoped() {
    let summary = runtime_doctor_fixture_summary(ROUTE_SCOPED_PROFILE_HEALTH_LOG);
    let value = runtime_doctor_json_value(&summary);

    assert_eq!(value["marker_counts"]["profile_health"], 1);
    assert_eq!(value["marker_counts"]["stream_read_error"], 1);
    assert_eq!(
        value["marker_last_fields"]["profile_health"]["profile"],
        "alpha"
    );
    assert_eq!(
        value["marker_last_fields"]["profile_health"]["route"],
        "responses"
    );
    assert_eq!(value["marker_last_fields"]["profile_health"]["score"], "43");
    assert_eq!(value["route_profile_events"].as_array().unwrap().len(), 2);
    assert_eq!(value["route_health"][0]["profile"], "alpha");
    assert_eq!(value["route_health"][0]["route"], "responses");
    assert_eq!(value["route_health"][0]["event_count"], 2);
    assert_eq!(value["route_health"][0]["health_score"], 43);
    assert_eq!(
        value["route_health"][0]["health_reason"],
        "stream_read_error"
    );
    assert_eq!(value["transport_pressure"], "elevated");
    assert!(runtime_doctor_json_string(&value, "diagnosis").contains("alpha/responses"));
}

#[test]
fn runtime_doctor_fixture_persistence_backpressure_surfaces_queue_details() {
    let summary = runtime_doctor_fixture_summary(PERSISTENCE_BACKPRESSURE_LOG);
    let value = runtime_doctor_json_value(&summary);

    assert_eq!(value["marker_counts"]["state_save_queue_backpressure"], 1);
    assert_eq!(
        value["marker_counts"]["continuation_journal_queue_backpressure"],
        1
    );
    assert_eq!(value["state_save_queue_backlog"], 12);
    assert_eq!(value["continuation_journal_save_backlog"], 9);
    assert_eq!(value["continuation_journal_save_lag_ms"], 215);
    assert_eq!(value["persistence_pressure"], "elevated");
    assert_eq!(value["failure_class_counts"]["persistence"], 2);
    assert!(
        runtime_doctor_json_string(&value, "diagnosis")
            .contains("background persistence queue backpressure")
    );
}

#[test]
fn runtime_doctor_fixture_previous_response_fail_closed_surfaces_guard() {
    let summary = runtime_doctor_fixture_summary(PREVIOUS_RESPONSE_FAIL_CLOSED_LOG);
    let value = runtime_doctor_json_value(&summary);

    assert_eq!(value["marker_counts"]["previous_response_not_found"], 1);
    assert_eq!(
        value["marker_counts"]["previous_response_fresh_fallback_blocked"],
        1
    );
    assert_eq!(
        value["previous_response_not_found_by_route"]["responses"],
        1
    );
    assert_eq!(value["previous_response_not_found_by_transport"]["http"], 1);
    assert_eq!(
        value["marker_last_fields"]["previous_response_fresh_fallback_blocked"]["request_shape"],
        "continuation_only"
    );
    assert_eq!(
        value["facet_counts"]["request_shape"]["continuation_only"],
        1
    );
    assert!(
        runtime_doctor_json_string(&value, "diagnosis")
            .contains("context-dependent previous_response_id continuation failed closed")
    );
}

#[test]
fn runtime_doctor_fixture_websocket_connect_overflow_surfaces_guidance() {
    let summary = runtime_doctor_fixture_summary(WEBSOCKET_CONNECT_OVERFLOW_LOG);
    let value = runtime_doctor_json_value(&summary);

    assert_eq!(
        value["marker_counts"]["websocket_connect_overflow_enqueue"],
        1
    );
    assert_eq!(
        value["marker_counts"]["websocket_connect_overflow_dispatch"],
        1
    );
    assert_eq!(
        value["marker_counts"]["websocket_connect_overflow_reject"],
        1
    );
    assert_eq!(
        value["marker_counts"]["websocket_connect_overflow_rejected"],
        1
    );
    assert_eq!(value["transport_pressure"], "elevated");
    assert_eq!(value["failure_class_counts"]["admission"], 2);
    assert_eq!(value["failure_class_counts"]["transport"], 2);
    assert!(
        runtime_doctor_json_string(&value, "diagnosis")
            .contains("websocket connect work was rejected")
    );
}

#[test]
fn runtime_doctor_fixture_profile_auth_recovery_surfaces_guidance() {
    let summary = runtime_doctor_fixture_summary(PROFILE_AUTH_RECOVERY_LOG);
    let value = runtime_doctor_json_value(&summary);

    assert_eq!(value["marker_counts"]["profile_auth_recovered"], 1);
    assert_eq!(value["marker_counts"]["profile_auth_recovery_failed"], 1);
    assert_eq!(value["failure_class_counts"]["auth"], 1);
    assert!(
        runtime_doctor_json_string(&value, "diagnosis").contains("profile auth recovery failed")
    );
}

#[test]
fn runtime_doctor_fixture_request_timeline_surfaces_latest_request() {
    let summary = runtime_doctor_fixture_summary(REQUEST_TIMELINE_LOG);
    let value = runtime_doctor_json_value(&summary);

    assert_eq!(summary.latest_request_id.as_deref(), Some("42"));
    assert_eq!(summary.latest_request_timeline.len(), 4);
    assert_eq!(value["latest_request_id"], "42");
    assert_eq!(value["selection_summary"]["picked"], 1);
    assert_eq!(value["selection_summary"]["kept"], 1);
    assert_eq!(value["selection_summary"]["blocked"], 1);
    assert_eq!(value["selection_summary"]["selected_profiles"]["alpha"], 1);
    assert_eq!(value["selection_summary"]["rejected_profiles"]["beta"], 1);
    assert_eq!(
        value["selection_summary"]["rejection_reasons"]["quota_critical_floor_before_send"],
        1
    );
    assert_eq!(value["latest_request_timeline"][0]["phase"], "selection");
    assert_eq!(
        value["latest_request_timeline"][0]["marker"],
        "selection_keep_affinity"
    );
    assert_eq!(value["latest_request_timeline"][1]["phase"], "pre_send");
    assert_eq!(
        value["latest_request_timeline"][2]["marker"],
        "upstream_connect_http"
    );
    assert_eq!(
        value["latest_request_timeline"][2]["timestamp"],
        "2026-04-24T04:00:01.100Z"
    );
    assert_eq!(value["latest_request_timeline"][3]["phase"], "fail");
    assert!(
        value["latest_request_timeline"][2]["detail"]
            .as_str()
            .expect("timeline detail should be a string")
            .contains("transport=http"),
        "timeline should merge JSON message fields with structured fields: {value:#?}"
    );
}

#[test]
fn runtime_doctor_json_value_keeps_profile_and_route_shape() {
    let summary = RuntimeDoctorSummary {
        profiles: vec![RuntimeDoctorProfileSummary {
            profile: "alpha".to_string(),
            quota_freshness: "fresh".to_string(),
            quota_age_seconds: 5,
            retry_backoff_until: Some(11),
            transport_backoff_until: Some(13),
            routes: vec![RuntimeDoctorRouteSummary {
                route: "responses".to_string(),
                circuit_state: "closed".to_string(),
                circuit_until: Some(17),
                transport_backoff_until: Some(19),
                health_score: 21,
                bad_pairing_score: 23,
                performance_score: 25,
                quota_band: "healthy".to_string(),
                five_hour_status: "ok".to_string(),
                weekly_status: "ok".to_string(),
            }],
        }],
        ..RuntimeDoctorSummary::default()
    };

    let value = runtime_doctor_json_value(&summary);
    let profile = &value["profiles"][0];
    let route = &profile["routes"][0];

    assert_eq!(
        json_object_keys(profile),
        BTreeSet::from([
            "profile".to_string(),
            "quota_freshness".to_string(),
            "quota_age_seconds".to_string(),
            "retry_backoff_until".to_string(),
            "transport_backoff_until".to_string(),
            "routes".to_string(),
        ])
    );
    assert_eq!(
        json_object_keys(route),
        BTreeSet::from([
            "route".to_string(),
            "circuit_state".to_string(),
            "circuit_until".to_string(),
            "transport_backoff_until".to_string(),
            "health_score".to_string(),
            "bad_pairing_score".to_string(),
            "performance_score".to_string(),
            "quota_band".to_string(),
            "five_hour_status".to_string(),
            "weekly_status".to_string(),
        ])
    );
    assert_eq!(profile["profile"], "alpha");
    assert_eq!(route["route"], "responses");
    assert_eq!(route["health_score"], 21);
}
