use super::{RuntimeDoctorPolicySettingSuggestion, RuntimeDoctorPolicySuggestion};
use crate::diagnosis::{runtime_doctor_marker_count, runtime_doctor_marker_last_field as field};
use crate::markers::RUNTIME_DOCTOR_WEBSOCKET_CONNECT_OVERFLOW_MARKERS;
use crate::{RuntimeDoctorSummary, RuntimeDoctorTuningSnapshot};
use std::fmt::Write as _;

const MAX_MARKER_COUNT: usize = 1_000_000;
const MAX_TUNING_VALUE: u64 = 4_000_000_000;
const SECTION: &str = "runtime_proxy";

struct SuggestionMetadata {
    id: &'static str,
    title: &'static str,
    severity: &'static str,
    markers: &'static [&'static str],
}

fn marker_count(summary: &RuntimeDoctorSummary, marker: &str) -> usize {
    runtime_doctor_marker_count(summary, marker).min(MAX_MARKER_COUNT)
}

fn observation(summary: &RuntimeDoctorSummary, marker: &str, key: &str) -> Option<u64> {
    field(summary, marker, key)?
        .parse::<u64>()
        .ok()
        .map(bounded)
}

fn bounded(value: u64) -> u64 {
    value.min(MAX_TUNING_VALUE)
}

fn scale_up(value: u64) -> u64 {
    let base = value.max(1);
    bounded(base + base.div_ceil(2))
}

fn scale_down(value: u64) -> u64 {
    (value * 3).div_ceil(4).max(1)
}

fn admission_target(summary: &RuntimeDoctorSummary, marker: &str, current: u64) -> u64 {
    let observed_limit = observation(summary, marker, "limit").unwrap_or(current);
    let observed_load = observation(summary, marker, "active").unwrap_or(current);
    scale_up(current.max(observed_limit).max(observed_load + 1))
}

fn setting(
    key: impl Into<String>,
    current_value: u64,
    suggested_value: u64,
    rationale: impl Into<String>,
) -> RuntimeDoctorPolicySettingSuggestion {
    RuntimeDoctorPolicySettingSuggestion {
        section: SECTION.to_owned(),
        key: key.into(),
        current_value,
        suggested_value,
        rationale: rationale.into(),
    }
}

fn suggestion(
    metadata: SuggestionMetadata,
    reason: String,
    settings: Vec<RuntimeDoctorPolicySettingSuggestion>,
) -> RuntimeDoctorPolicySuggestion {
    let mut snippet = format!("[{SECTION}]");
    for setting in &settings {
        write!(snippet, "\n{} = {}", setting.key, setting.suggested_value)
            .expect("writing to a String cannot fail");
    }
    RuntimeDoctorPolicySuggestion {
        id: metadata.id.to_owned(),
        title: metadata.title.to_owned(),
        severity: metadata.severity.to_owned(),
        reason,
        markers: metadata
            .markers
            .iter()
            .copied()
            .map(str::to_owned)
            .collect(),
        settings,
        snippet,
    }
}

struct WebsocketExecutor {
    workers: usize,
    queue_capacity: usize,
    overflow_capacity: usize,
    key_prefix: &'static str,
}

fn websocket_suggestion(
    summary: &RuntimeDoctorSummary,
    metadata: SuggestionMetadata,
    executor: WebsocketExecutor,
) -> Option<RuntimeDoctorPolicySuggestion> {
    let marker = metadata
        .markers
        .iter()
        .copied()
        .find(|marker| marker_count(summary, marker) > 0)?;
    let count = metadata
        .markers
        .iter()
        .map(|marker| marker_count(summary, marker))
        .sum::<usize>()
        .min(MAX_MARKER_COUNT);

    let workers = bounded(executor.workers as u64);
    let queue = bounded(executor.queue_capacity as u64);
    let overflow = bounded(executor.overflow_capacity as u64);
    let target_workers =
        scale_up(workers.max(observation(summary, marker, "worker_count").unwrap_or(workers)));
    let target_queue = scale_up(
        queue
            .max(observation(summary, marker, "queue_capacity").unwrap_or(queue))
            .max(target_workers),
    );
    let pending = observation(summary, marker, "overflow_pending").unwrap_or_default();
    let max_pending = observation(summary, marker, "overflow_max_pending").unwrap_or_default();
    let target_overflow = scale_up(overflow.max(pending).max(max_pending).max(target_queue));

    let prefix = executor.key_prefix;
    Some(suggestion(
        metadata,
        format!(
            "{count} websocket executor overflow marker(s), latest={marker}; raise only for bursty session starts"
        ),
        vec![
            setting(
                format!("{prefix}_worker_count"),
                workers,
                target_workers,
                "increase bounded executor parallelism",
            ),
            setting(
                format!("{prefix}_queue_capacity"),
                queue,
                target_queue,
                "increase bounded executor queue capacity",
            ),
            setting(
                format!("{prefix}_overflow_capacity"),
                overflow,
                target_overflow,
                "increase burst overflow buffering after the bounded queue fills",
            ),
        ],
    ))
}

fn lane_suggestion(
    summary: &RuntimeDoctorSummary,
    snapshot: RuntimeDoctorTuningSnapshot,
    global_limit: u64,
) -> Option<RuntimeDoctorPolicySuggestion> {
    const MARKER: &str = "runtime_proxy_lane_limit_reached";
    let count = marker_count(summary, MARKER);
    if count == 0 {
        return None;
    }
    let lane = field(summary, MARKER, "lane").unwrap_or("responses");
    let (key, current_limit) = match lane {
        "responses" => ("responses_active_limit", snapshot.lane_limits.responses),
        "compact" => ("compact_active_limit", snapshot.lane_limits.compact),
        "websocket" => ("websocket_active_limit", snapshot.lane_limits.websocket),
        "standard" => ("standard_active_limit", snapshot.lane_limits.standard),
        _ => return None,
    };
    let current_limit = bounded(current_limit as u64);
    let target_limit = admission_target(summary, MARKER, current_limit);
    let mut settings = vec![setting(
        key,
        current_limit,
        target_limit,
        format!("raise the {lane} lane cap after repeated lane-limit markers"),
    )];
    if target_limit >= global_limit {
        settings.push(setting(
            "active_request_limit",
            global_limit,
            bounded(target_limit + 2),
            "keep the global admission cap above the suggested lane cap",
        ));
    }
    Some(suggestion(
        SuggestionMetadata {
            id: "lane_pressure",
            title: "Lane pressure",
            severity: "medium",
            markers: &[MARKER],
        },
        format!(
            "{count} lane-limit marker(s) on lane={lane}; apply only if host/network headroom exists"
        ),
        settings,
    ))
}

pub fn runtime_doctor_policy_suggestions(
    summary: &RuntimeDoctorSummary,
    snapshot: RuntimeDoctorTuningSnapshot,
) -> Vec<RuntimeDoctorPolicySuggestion> {
    let global_limit = bounded(snapshot.active_request_limit as u64);
    let soft_limit = bounded(snapshot.profile_inflight_soft_limit as u64);
    let hard_limit = bounded(snapshot.profile_inflight_hard_limit as u64);
    let mut proposals = Vec::new();
    proposals.extend(lane_suggestion(summary, snapshot, global_limit));

    let active_count = marker_count(summary, "runtime_proxy_active_limit_reached");
    if active_count > 0 {
        let target = admission_target(summary, "runtime_proxy_active_limit_reached", global_limit);
        proposals.push(suggestion(
            SuggestionMetadata {
                id: "active_request_pressure",
                title: "Active request pressure",
                severity: "medium",
                markers: &["runtime_proxy_active_limit_reached"],
            },
            format!("{active_count} global active-limit marker(s); raise only if local CPU/network is not saturated"),
            vec![setting(
                "active_request_limit",
                global_limit,
                target,
                "allow more pre-commit requests through local admission",
            )],
        ));
    }

    let inflight_count = marker_count(summary, "profile_inflight_saturated");
    if inflight_count > 0 {
        let observed =
            observation(summary, "profile_inflight_saturated", "hard_limit").unwrap_or(hard_limit);
        let target_hard = scale_up(hard_limit.max(observed));
        let target_soft = scale_up(soft_limit).min((target_hard - 1).max(1));
        let profile = field(summary, "profile_inflight_saturated", "profile").unwrap_or("unknown");
        proposals.push(suggestion(
            SuggestionMetadata {
                id: "profile_inflight_saturation",
                title: "Profile in-flight saturation",
                severity: "medium",
                markers: &["profile_inflight_saturated"],
            },
            format!("{inflight_count} per-profile in-flight saturation marker(s), latest profile={profile}; raise only if account fan-out is intentional"),
            vec![
                setting(
                    "profile_inflight_soft_limit",
                    soft_limit,
                    target_soft,
                    "delay soft load penalty until a profile has more concurrent work",
                ),
                setting(
                    "profile_inflight_hard_limit",
                    hard_limit,
                    target_hard,
                    "raise the fresh-selection hard cap for a busy profile",
                ),
            ],
        ));
    }

    proposals.extend(websocket_suggestion(
        summary,
        SuggestionMetadata {
            id: "websocket_connect_overflow",
            title: "Websocket connect overflow",
            severity: "medium",
            markers: RUNTIME_DOCTOR_WEBSOCKET_CONNECT_OVERFLOW_MARKERS,
        },
        WebsocketExecutor {
            workers: snapshot.websocket_connect_worker_count,
            queue_capacity: snapshot.websocket_connect_queue_capacity,
            overflow_capacity: snapshot.websocket_connect_overflow_capacity,
            key_prefix: "websocket_connect",
        },
    ));
    proposals.extend(websocket_suggestion(
        summary,
        SuggestionMetadata {
            id: "websocket_dns_overflow",
            title: "Websocket DNS overflow",
            severity: "medium",
            markers: &[
                "websocket_dns_overflow_reject",
                "websocket_dns_overflow_enqueue",
                "websocket_dns_overflow_dispatch",
            ],
        },
        WebsocketExecutor {
            workers: snapshot.websocket_dns_worker_count,
            queue_capacity: snapshot.websocket_dns_queue_capacity,
            overflow_capacity: snapshot.websocket_dns_overflow_capacity,
            key_prefix: "websocket_dns",
        },
    ));

    let state = marker_count(summary, "state_save_queue_backpressure");
    let journal = marker_count(summary, "continuation_journal_queue_backpressure");
    if state > 0 || journal > 0 {
        let compact = bounded(snapshot.lane_limits.compact as u64);
        let standard = bounded(snapshot.lane_limits.standard as u64);
        let pressure_wait = bounded(snapshot.pressure_admission_wait_budget_ms);
        let wait = bounded(snapshot.admission_wait_budget_ms);
        proposals.push(suggestion(
            SuggestionMetadata {
                id: "persistence_backpressure",
                title: "Persistence backpressure",
                severity: "medium",
                markers: &["state_save_queue_backpressure", "continuation_journal_queue_backpressure"],
            },
            format!("state-save backpressure={state}, continuation-journal backpressure={journal}; throttle churn while queues drain"),
            vec![
                setting(
                    "compact_active_limit",
                    compact,
                    scale_down(compact),
                    "reduce fresh compact churn that creates continuation state writes",
                ),
                setting(
                    "standard_active_limit",
                    standard,
                    scale_down(standard),
                    "reduce side-lane churn while persistence is behind",
                ),
                setting(
                    "pressure_admission_wait_budget_ms",
                    pressure_wait,
                    bounded(pressure_wait.max(wait) + 500),
                    "let pressure-mode admission wait briefly for queues to drain",
                ),
            ],
        ));
    }

    let health = marker_count(summary, "profile_health");
    if health > 0 {
        let target_soft = scale_down(soft_limit);
        let target_hard = scale_down(hard_limit).max(target_soft + 1);
        let profile = field(summary, "profile_health", "profile").unwrap_or("unknown");
        let route = field(summary, "profile_health", "route").unwrap_or("unknown");
        let reason = field(summary, "profile_health", "reason").unwrap_or("unknown");
        proposals.push(suggestion(
            SuggestionMetadata {
                id: "route_scoped_profile_health",
                title: "Route-scoped profile health",
                severity: "low",
                markers: &["profile_health"],
            },
            format!("{health} route-scoped health marker(s), latest={profile}/{route} reason={reason}; lower per-profile fresh pressure if this repeats"),
            vec![
                setting(
                    "profile_inflight_soft_limit",
                    soft_limit,
                    target_soft,
                    "spread fresh work away from accounts accumulating route-specific health penalties",
                ),
                setting(
                    "profile_inflight_hard_limit",
                    hard_limit,
                    target_hard,
                    "cap fresh work per profile more tightly while route health recovers",
                ),
            ],
        ));
    }

    proposals
}
