use super::*;

use crate::markers::RUNTIME_DOCTOR_WEBSOCKET_CONNECT_OVERFLOW_MARKERS;
use prodex_mojo_core::rich::*;

fn runtime_doctor_plan_marker_last_field<'a>(
    summary: &'a RuntimeDoctorSummary,
    marker: &str,
    field: &str,
) -> Option<&'a str> {
    summary
        .marker_last_fields
        .get(marker)
        .and_then(|fields| fields.get(field))
        .map(String::as_str)
}

fn runtime_doctor_plan_count(summary: &RuntimeDoctorSummary, marker: &'static str) -> i64 {
    summary
        .marker_counts
        .get(marker)
        .copied()
        .unwrap_or_default()
        .min(RUNTIME_DOCTOR_PLAN_MAX_COUNT as usize) as i64
}

fn runtime_doctor_plan_optional_field(
    summary: &RuntimeDoctorSummary,
    marker: &str,
    field: &str,
) -> i64 {
    runtime_doctor_plan_marker_last_field(summary, marker, field)
        .and_then(|value| value.parse::<u64>().ok())
        .map(|value| value.min(RUNTIME_DOCTOR_PLAN_MAX_SCALAR as u64) as i64)
        .unwrap_or(-1)
}

fn runtime_doctor_plan_latest_marker(
    summary: &RuntimeDoctorSummary,
    markers: &[&'static str],
) -> Option<&'static str> {
    markers
        .iter()
        .copied()
        .find(|marker| runtime_doctor_plan_count(summary, marker) > 0)
}

fn runtime_doctor_plan_latest_field(
    summary: &RuntimeDoctorSummary,
    marker: Option<&'static str>,
    field: &str,
) -> i64 {
    marker
        .map(|marker| runtime_doctor_plan_optional_field(summary, marker, field))
        .unwrap_or(-1)
}

fn runtime_doctor_plan_lane(summary: &RuntimeDoctorSummary) -> i64 {
    match runtime_doctor_plan_marker_last_field(summary, "runtime_proxy_lane_limit_reached", "lane")
    {
        Some("responses") => RUNTIME_DOCTOR_PLAN_LANE_RESPONSES,
        Some("compact") => RUNTIME_DOCTOR_PLAN_LANE_COMPACT,
        Some("websocket") => RUNTIME_DOCTOR_PLAN_LANE_WEBSOCKET,
        Some("standard") => RUNTIME_DOCTOR_PLAN_LANE_STANDARD,
        Some(_) => RUNTIME_DOCTOR_PLAN_LANE_OTHER,
        None => RUNTIME_DOCTOR_PLAN_LANE_MISSING,
    }
}

fn policy_plan_input(
    summary: &RuntimeDoctorSummary,
    snapshot: RuntimeDoctorTuningSnapshot,
) -> RuntimeDoctorPlanInput {
    let connect_marker = runtime_doctor_plan_latest_marker(
        summary,
        RUNTIME_DOCTOR_WEBSOCKET_CONNECT_OVERFLOW_MARKERS,
    );
    let dns_marker = runtime_doctor_plan_latest_marker(summary, DNS_OVERFLOW_MARKERS);
    let counts = RuntimeDoctorPlanMarkerCounts {
        lane: runtime_doctor_plan_count(summary, "runtime_proxy_lane_limit_reached"),
        active: runtime_doctor_plan_count(summary, "runtime_proxy_active_limit_reached"),
        profile_inflight: runtime_doctor_plan_count(summary, "profile_inflight_saturated"),
        profile_health: runtime_doctor_plan_count(summary, "profile_health"),
        websocket_rejected: runtime_doctor_plan_count(
            summary,
            "websocket_connect_overflow_rejected",
        ),
        websocket_reject: runtime_doctor_plan_count(summary, "websocket_connect_overflow_reject"),
        websocket_enqueue: runtime_doctor_plan_count(summary, "websocket_connect_overflow_enqueue"),
        websocket_dispatch: runtime_doctor_plan_count(
            summary,
            "websocket_connect_overflow_dispatch",
        ),
        state_backpressure: runtime_doctor_plan_count(summary, "state_save_queue_backpressure"),
        journal_backpressure: runtime_doctor_plan_count(
            summary,
            "continuation_journal_queue_backpressure",
        ),
        dns_reject: runtime_doctor_plan_count(summary, "websocket_dns_overflow_reject"),
        dns_enqueue: runtime_doctor_plan_count(summary, "websocket_dns_overflow_enqueue"),
        dns_dispatch: runtime_doctor_plan_count(summary, "websocket_dns_overflow_dispatch"),
        ..Default::default()
    };
    let observations = RuntimeDoctorPlanObservations {
        lane_active: runtime_doctor_plan_optional_field(
            summary,
            "runtime_proxy_lane_limit_reached",
            "active",
        ),
        lane_limit: runtime_doctor_plan_optional_field(
            summary,
            "runtime_proxy_lane_limit_reached",
            "limit",
        ),
        active_active: runtime_doctor_plan_optional_field(
            summary,
            "runtime_proxy_active_limit_reached",
            "active",
        ),
        active_limit: runtime_doctor_plan_optional_field(
            summary,
            "runtime_proxy_active_limit_reached",
            "limit",
        ),
        inflight_hard_limit: runtime_doctor_plan_optional_field(
            summary,
            "profile_inflight_saturated",
            "hard_limit",
        ),
        websocket_pending: runtime_doctor_plan_latest_field(
            summary,
            connect_marker,
            "overflow_pending",
        ),
        websocket_max_pending: runtime_doctor_plan_latest_field(
            summary,
            connect_marker,
            "overflow_max_pending",
        ),
        websocket_worker_count: runtime_doctor_plan_latest_field(
            summary,
            connect_marker,
            "worker_count",
        ),
        websocket_queue_capacity: runtime_doctor_plan_latest_field(
            summary,
            connect_marker,
            "queue_capacity",
        ),
        dns_pending: runtime_doctor_plan_latest_field(summary, dns_marker, "overflow_pending"),
        dns_max_pending: runtime_doctor_plan_latest_field(
            summary,
            dns_marker,
            "overflow_max_pending",
        ),
        dns_worker_count: runtime_doctor_plan_latest_field(summary, dns_marker, "worker_count"),
        dns_queue_capacity: runtime_doctor_plan_latest_field(summary, dns_marker, "queue_capacity"),
        ..Default::default()
    };
    RuntimeDoctorPlanInput {
        operation: RUNTIME_DOCTOR_PLAN_OP_POLICY_SUGGESTIONS,
        lane: runtime_doctor_plan_lane(summary),
        counts,
        observations,
        tuning: tuning(snapshot),
        ..Default::default()
    }
}

fn tuning(snapshot: RuntimeDoctorTuningSnapshot) -> RuntimeDoctorPlanTuning {
    let bounded = |value: u64| value.min(RUNTIME_DOCTOR_PLAN_MAX_SCALAR as u64) as i64;
    let bounded_usize = |value: usize| value.min(RUNTIME_DOCTOR_PLAN_MAX_SCALAR as usize) as i64;
    RuntimeDoctorPlanTuning {
        active_request_limit: bounded_usize(snapshot.active_request_limit),
        responses_active_limit: bounded_usize(snapshot.lane_limits.responses),
        compact_active_limit: bounded_usize(snapshot.lane_limits.compact),
        websocket_active_limit: bounded_usize(snapshot.lane_limits.websocket),
        standard_active_limit: bounded_usize(snapshot.lane_limits.standard),
        admission_wait_budget_ms: bounded(snapshot.admission_wait_budget_ms),
        pressure_admission_wait_budget_ms: bounded(snapshot.pressure_admission_wait_budget_ms),
        websocket_connect_worker_count: bounded_usize(snapshot.websocket_connect_worker_count),
        websocket_connect_queue_capacity: bounded_usize(snapshot.websocket_connect_queue_capacity),
        websocket_connect_overflow_capacity: bounded_usize(
            snapshot.websocket_connect_overflow_capacity,
        ),
        websocket_dns_worker_count: bounded_usize(snapshot.websocket_dns_worker_count),
        websocket_dns_queue_capacity: bounded_usize(snapshot.websocket_dns_queue_capacity),
        websocket_dns_overflow_capacity: bounded_usize(snapshot.websocket_dns_overflow_capacity),
        profile_inflight_soft_limit: bounded_usize(snapshot.profile_inflight_soft_limit),
        profile_inflight_hard_limit: bounded_usize(snapshot.profile_inflight_hard_limit),
    }
}

const DNS_OVERFLOW_MARKERS: &[&str] = &[
    "websocket_dns_overflow_reject",
    "websocket_dns_overflow_enqueue",
    "websocket_dns_overflow_dispatch",
];

fn policy_suggestion_labels(id: i64) -> (&'static str, &'static str, &'static [&'static str]) {
    match id {
        RUNTIME_DOCTOR_PLAN_SUGGESTION_LANE => (
            "lane_pressure",
            "Lane pressure",
            &["runtime_proxy_lane_limit_reached"],
        ),
        RUNTIME_DOCTOR_PLAN_SUGGESTION_ACTIVE => (
            "active_request_pressure",
            "Active request pressure",
            &["runtime_proxy_active_limit_reached"],
        ),
        RUNTIME_DOCTOR_PLAN_SUGGESTION_PROFILE_INFLIGHT => (
            "profile_inflight_saturation",
            "Profile in-flight saturation",
            &["profile_inflight_saturated"],
        ),
        RUNTIME_DOCTOR_PLAN_SUGGESTION_WEBSOCKET_CONNECT => (
            "websocket_connect_overflow",
            "Websocket connect overflow",
            RUNTIME_DOCTOR_WEBSOCKET_CONNECT_OVERFLOW_MARKERS,
        ),
        RUNTIME_DOCTOR_PLAN_SUGGESTION_WEBSOCKET_DNS => (
            "websocket_dns_overflow",
            "Websocket DNS overflow",
            DNS_OVERFLOW_MARKERS,
        ),
        RUNTIME_DOCTOR_PLAN_SUGGESTION_PERSISTENCE => (
            "persistence_backpressure",
            "Persistence backpressure",
            &[
                "state_save_queue_backpressure",
                "continuation_journal_queue_backpressure",
            ],
        ),
        RUNTIME_DOCTOR_PLAN_SUGGESTION_ROUTE_HEALTH => (
            "route_scoped_profile_health",
            "Route-scoped profile health",
            &["profile_health"],
        ),
        _ => unreachable!("validated runtime-doctor suggestion ID"),
    }
}

fn policy_setting_key(key: i64) -> &'static str {
    match key {
        RUNTIME_DOCTOR_PLAN_SETTING_RESPONSES_ACTIVE => "responses_active_limit",
        RUNTIME_DOCTOR_PLAN_SETTING_COMPACT_ACTIVE => "compact_active_limit",
        RUNTIME_DOCTOR_PLAN_SETTING_WEBSOCKET_ACTIVE => "websocket_active_limit",
        RUNTIME_DOCTOR_PLAN_SETTING_STANDARD_ACTIVE => "standard_active_limit",
        RUNTIME_DOCTOR_PLAN_SETTING_ACTIVE_REQUEST => "active_request_limit",
        RUNTIME_DOCTOR_PLAN_SETTING_PROFILE_SOFT => "profile_inflight_soft_limit",
        RUNTIME_DOCTOR_PLAN_SETTING_PROFILE_HARD => "profile_inflight_hard_limit",
        RUNTIME_DOCTOR_PLAN_SETTING_CONNECT_WORKERS => "websocket_connect_worker_count",
        RUNTIME_DOCTOR_PLAN_SETTING_CONNECT_QUEUE => "websocket_connect_queue_capacity",
        RUNTIME_DOCTOR_PLAN_SETTING_CONNECT_OVERFLOW => "websocket_connect_overflow_capacity",
        RUNTIME_DOCTOR_PLAN_SETTING_DNS_WORKERS => "websocket_dns_worker_count",
        RUNTIME_DOCTOR_PLAN_SETTING_DNS_QUEUE => "websocket_dns_queue_capacity",
        RUNTIME_DOCTOR_PLAN_SETTING_DNS_OVERFLOW => "websocket_dns_overflow_capacity",
        RUNTIME_DOCTOR_PLAN_SETTING_PRESSURE_WAIT => "pressure_admission_wait_budget_ms",
        _ => unreachable!("validated runtime-doctor setting key"),
    }
}

fn policy_setting_rationale(id: i64, key: i64, lane: &str) -> String {
    let rationale = match (id, key) {
        (RUNTIME_DOCTOR_PLAN_SUGGESTION_LANE, RUNTIME_DOCTOR_PLAN_SETTING_ACTIVE_REQUEST) => {
            "keep the global admission cap above the suggested lane cap"
        }
        (RUNTIME_DOCTOR_PLAN_SUGGESTION_LANE, _) => {
            return format!("raise the {lane} lane cap after repeated lane-limit markers");
        }
        (RUNTIME_DOCTOR_PLAN_SUGGESTION_ACTIVE, _) => {
            "allow more pre-commit requests through local admission"
        }
        (
            RUNTIME_DOCTOR_PLAN_SUGGESTION_PROFILE_INFLIGHT,
            RUNTIME_DOCTOR_PLAN_SETTING_PROFILE_SOFT,
        ) => "delay soft load penalty until a profile has more concurrent work",
        (RUNTIME_DOCTOR_PLAN_SUGGESTION_PROFILE_INFLIGHT, _) => {
            "raise the fresh-selection hard cap for a busy profile"
        }
        (
            RUNTIME_DOCTOR_PLAN_SUGGESTION_WEBSOCKET_CONNECT
            | RUNTIME_DOCTOR_PLAN_SUGGESTION_WEBSOCKET_DNS,
            key,
        ) => match key {
            RUNTIME_DOCTOR_PLAN_SETTING_CONNECT_WORKERS
            | RUNTIME_DOCTOR_PLAN_SETTING_DNS_WORKERS => "increase bounded executor parallelism",
            RUNTIME_DOCTOR_PLAN_SETTING_CONNECT_QUEUE | RUNTIME_DOCTOR_PLAN_SETTING_DNS_QUEUE => {
                "increase bounded executor queue capacity"
            }
            _ => "increase burst overflow buffering after the bounded queue fills",
        },
        (
            RUNTIME_DOCTOR_PLAN_SUGGESTION_PERSISTENCE,
            RUNTIME_DOCTOR_PLAN_SETTING_COMPACT_ACTIVE,
        ) => "reduce fresh compact churn that creates continuation state writes",
        (
            RUNTIME_DOCTOR_PLAN_SUGGESTION_PERSISTENCE,
            RUNTIME_DOCTOR_PLAN_SETTING_STANDARD_ACTIVE,
        ) => "reduce side-lane churn while persistence is behind",
        (RUNTIME_DOCTOR_PLAN_SUGGESTION_PERSISTENCE, _) => {
            "let pressure-mode admission wait briefly for queues to drain"
        }
        (RUNTIME_DOCTOR_PLAN_SUGGESTION_ROUTE_HEALTH, RUNTIME_DOCTOR_PLAN_SETTING_PROFILE_SOFT) => {
            "spread fresh work away from accounts accumulating route-specific health penalties"
        }
        (RUNTIME_DOCTOR_PLAN_SUGGESTION_ROUTE_HEALTH, _) => {
            "cap fresh work per profile more tightly while route health recovers"
        }
        _ => unreachable!("validated runtime-doctor suggestion ID"),
    };
    rationale.to_owned()
}

fn policy_suggestion_reason(
    summary: &RuntimeDoctorSummary,
    id: i64,
    count: i64,
    latest_marker: i64,
    lane: &str,
) -> String {
    match id {
        RUNTIME_DOCTOR_PLAN_SUGGESTION_LANE => {
            format!(
                "{count} lane-limit marker(s) on lane={lane}; apply only if host/network headroom exists"
            )
        }
        RUNTIME_DOCTOR_PLAN_SUGGESTION_ACTIVE => {
            format!(
                "{count} global active-limit marker(s); raise only if local CPU/network is not saturated"
            )
        }
        RUNTIME_DOCTOR_PLAN_SUGGESTION_PROFILE_INFLIGHT => {
            let profile = runtime_doctor_plan_marker_last_field(
                summary,
                "profile_inflight_saturated",
                "profile",
            )
            .unwrap_or("unknown");
            format!(
                "{count} per-profile in-flight saturation marker(s), latest profile={profile}; raise only if account fan-out is intentional"
            )
        }
        RUNTIME_DOCTOR_PLAN_SUGGESTION_WEBSOCKET_CONNECT
        | RUNTIME_DOCTOR_PLAN_SUGGESTION_WEBSOCKET_DNS => {
            let (markers, first_marker) = if id == RUNTIME_DOCTOR_PLAN_SUGGESTION_WEBSOCKET_CONNECT
            {
                (
                    RUNTIME_DOCTOR_WEBSOCKET_CONNECT_OVERFLOW_MARKERS,
                    RUNTIME_DOCTOR_PLAN_MARKER_WEBSOCKET_REJECTED,
                )
            } else {
                (
                    DNS_OVERFLOW_MARKERS,
                    RUNTIME_DOCTOR_PLAN_MARKER_WEBSOCKET_REJECT,
                )
            };
            let marker = usize::try_from(latest_marker - first_marker)
                .ok()
                .and_then(|index| markers.get(index))
                .copied()
                .unwrap_or("-");
            format!(
                "{count} websocket executor overflow marker(s), latest={marker}; raise only for bursty session starts"
            )
        }
        RUNTIME_DOCTOR_PLAN_SUGGESTION_PERSISTENCE => {
            let state = runtime_doctor_plan_count(summary, "state_save_queue_backpressure");
            let journal =
                runtime_doctor_plan_count(summary, "continuation_journal_queue_backpressure");
            format!(
                "state-save backpressure={state}, continuation-journal backpressure={journal}; throttle churn while queues drain"
            )
        }
        RUNTIME_DOCTOR_PLAN_SUGGESTION_ROUTE_HEALTH => {
            let field = |name| {
                runtime_doctor_plan_marker_last_field(summary, "profile_health", name)
                    .unwrap_or("unknown")
            };
            let profile = field("profile");
            let route = field("route");
            let reason = field("reason");
            format!(
                "{count} route-scoped health marker(s), latest={profile}/{route} reason={reason}; lower per-profile fresh pressure if this repeats"
            )
        }
        _ => unreachable!("validated runtime-doctor suggestion ID"),
    }
}

fn from_plan(
    summary: &RuntimeDoctorSummary,
    plan: &RuntimeDoctorPlan,
    index: usize,
) -> RuntimeDoctorPolicySuggestion {
    let id = plan.suggestion_ids[index];
    let severity = match plan.suggestion_severities[index] {
        RUNTIME_DOCTOR_PLAN_SEVERITY_LOW => "low",
        _ => "medium",
    };
    let lane =
        runtime_doctor_plan_marker_last_field(summary, "runtime_proxy_lane_limit_reached", "lane")
            .unwrap_or("responses");
    let (name, title, markers) = policy_suggestion_labels(id);
    let reason = policy_suggestion_reason(
        summary,
        id,
        plan.suggestion_counts[index],
        plan.suggestion_markers[index],
        lane,
    );

    let setting_count = plan.suggestion_setting_counts[index] as usize;
    let settings = (0..setting_count)
        .map(|setting| {
            let flat = index * RUNTIME_DOCTOR_PLAN_MAX_SETTINGS + setting;
            let key = plan.setting_keys[flat];
            RuntimeDoctorPolicySettingSuggestion {
                section: "runtime_proxy".to_string(),
                key: policy_setting_key(key).to_owned(),
                current_value: plan.setting_current_values[flat] as u64,
                suggested_value: plan.setting_suggested_values[flat] as u64,
                rationale: policy_setting_rationale(id, key, lane),
            }
        })
        .collect::<Vec<_>>();

    let mut snippet = vec!["[runtime_proxy]".to_string()];
    for setting in &settings {
        snippet.push(format!("{} = {}", setting.key, setting.suggested_value));
    }

    RuntimeDoctorPolicySuggestion {
        id: name.to_owned(),
        title: title.to_owned(),
        severity: severity.to_string(),
        reason,
        markers: markers.iter().copied().map(str::to_owned).collect(),
        settings,
        snippet: snippet.join("\n"),
    }
}

pub(super) fn policy_suggestions(
    summary: &RuntimeDoctorSummary,
    snapshot: RuntimeDoctorTuningSnapshot,
) -> Vec<RuntimeDoctorPolicySuggestion> {
    let plan = runtime_doctor_plan(policy_plan_input(summary, snapshot))
        .expect("Mojo runtime-doctor policy plan returned invalid output");
    (0..plan.suggestion_count as usize)
        .map(|index| from_plan(summary, &plan, index))
        .collect()
}
