use super::final_summary::runtime_doctor_has_context_dependent_fail_closed;
use super::marker_accessors::{
    runtime_doctor_marker_count, runtime_doctor_marker_last_field as field,
    runtime_doctor_marker_last_usize_field, runtime_doctor_marker_scope,
};
use super::{RuntimeDoctorSummary, runtime_doctor_top_facet};
use crate::markers::RUNTIME_DOCTOR_WEBSOCKET_CONNECT_OVERFLOW_MARKERS;
use std::fmt::Write as _;

fn append_load(message: &mut String, active: Option<&str>, limit: Option<&str>) {
    if let (Some(active), Some(limit)) = (active, limit) {
        write!(message, " Latest load: {active}/{limit}.")
            .expect("writing to a String cannot fail");
    }
}

pub fn runtime_doctor_previous_response_fail_closed_next_step(
    summary: &RuntimeDoctorSummary,
) -> String {
    let reason = field(
        summary,
        "previous_response_fresh_fallback_blocked",
        "reason",
    )
    .unwrap_or("unknown_reason");
    if runtime_doctor_has_context_dependent_fail_closed(summary) {
        return format!(
            "Inspect `previous_response_not_found`, affinity bindings, and owning-profile chain markers before retrying; Prodex failed closed because this follow-up is context-dependent and cannot be replayed safely. Start a fresh turn only if context continuity can be abandoned. Latest guard: {reason}."
        );
    }
    format!(
        "Inspect `previous_response_not_found` and `chain_dead_upstream_confirmed` for the owning context before retrying; fail-closed stale continuation handling blocks fresh replay when continuity is unverified. Start a fresh turn instead of forcing rotation if the owner cannot be recovered. Latest guard: {reason}."
    )
}

pub fn runtime_doctor_compact_final_failure_next_step(summary: &RuntimeDoctorSummary) -> String {
    let marker = "compact_final_failure";
    let exit = field(summary, marker, "exit").unwrap_or("-");
    if exit == "pressure" {
        return "Reduce fresh compact volume or wait for continuation-heavy traffic to drain before retrying compact.".to_owned();
    }
    let (mut message, ending) = match field(summary, marker, "reason") {
        Some("quota") => (
            "Inspect compact budget and candidate-exhausted markers".to_owned(),
            ", then retry after compact quota refreshes or another profile becomes eligible.",
        ),
        Some("overload") => (
            "Inspect compact overload and backoff markers".to_owned(),
            ", then retry after the local pressure clears.",
        ),
        Some("transport") => (
            "Inspect compact transport markers".to_owned(),
            "; Prodex backed off the failing route, so retry after short transport backoff or let a fresh compact select another eligible profile.",
        ),
        Some("inflight_saturation") => (
            "Wait for in-flight compact work to drain".to_owned(),
            " before retrying.",
        ),
        _ => (
            format!("Inspect compact exit markers around `{exit}`"),
            " and retry after the blocking condition clears.",
        ),
    };
    if let Some(profile) = field(summary, marker, "profile") {
        write!(message, " on profile {profile}").expect("writing to a String cannot fail");
    }
    message.push_str(ending);
    message
}

pub fn runtime_doctor_lane_pressure_next_step(summary: &RuntimeDoctorSummary) -> String {
    let marker = "runtime_proxy_lane_limit_reached";
    let lane = field(summary, marker, "lane").unwrap_or("unknown");
    let mut message = if lane == "responses" {
        "Reduce concurrent terminals or bursty side-lane work until the responses lane drains."
            .to_owned()
    } else {
        format!(
            "Inspect repeated lane={lane} markers and trim bursty {lane} traffic if it is starving responses."
        )
    };
    append_load(
        &mut message,
        field(summary, marker, "active"),
        field(summary, marker, "limit"),
    );
    message
}

pub fn runtime_doctor_active_pressure_next_step(summary: &RuntimeDoctorSummary) -> String {
    let marker = "runtime_proxy_active_limit_reached";
    let mut message =
        "Reduce concurrent fresh work or wait for in-flight requests to drain before retrying."
            .to_owned();
    append_load(
        &mut message,
        field(summary, marker, "active"),
        field(summary, marker, "limit"),
    );
    message
}

pub fn runtime_doctor_profile_inflight_saturated_next_step(
    summary: &RuntimeDoctorSummary,
) -> String {
    let marker = "profile_inflight_saturated";
    let mut message = "Wait for in-flight work".to_owned();
    if let Some(profile) = field(summary, marker, "profile") {
        write!(message, " on profile {profile}").expect("writing to a String cannot fail");
    }
    if let Some(limit) = field(summary, marker, "hard_limit") {
        write!(message, " to drop below hard limit {limit} before retrying, or let fresh selection land on another eligible profile.").expect("writing to a String cannot fail");
    } else {
        message.push_str(
            " to drain before retrying, or let fresh selection land on another eligible profile.",
        );
    }
    message
}

pub fn runtime_doctor_route_health_next_step(summary: &RuntimeDoctorSummary) -> String {
    let marker = "profile_health";
    let scope = runtime_doctor_marker_scope(summary, marker, "profile", "route")
        .unwrap_or_else(|| "that route".to_owned());
    let reason = field(summary, marker, "reason").unwrap_or("unknown_reason");
    format!(
        "Inspect recent transport or overload markers for {scope}, especially `{reason}`, and wait for that route score to decay before expecting fresh selection to reuse it."
    )
}

pub fn runtime_doctor_websocket_connect_overflow_next_step(
    summary: &RuntimeDoctorSummary,
) -> String {
    let marker = RUNTIME_DOCTOR_WEBSOCKET_CONNECT_OVERFLOW_MARKERS
        .iter()
        .copied()
        .find(|marker| runtime_doctor_marker_count(summary, marker) > 0)
        .unwrap_or("websocket_connect_overflow_dispatch");
    let guidance = match marker {
        "websocket_connect_overflow_rejected" | "websocket_connect_overflow_reject" => {
            "Reduce concurrent websocket session starts or wait for websocket connect workers to drain before retrying."
        }
        "websocket_connect_overflow_dispatch" => {
            "Overflow queued websocket connect work drained back into the bounded workers; inspect earlier enqueue/reject markers if dispatch repeats."
        }
        _ => {
            "Watch for matching dispatch or rejected markers; repeated enqueue means websocket connect workers are saturated."
        }
    };
    let reason = field(summary, marker, "reason").unwrap_or("unknown_reason");
    let pending = field(summary, marker, "overflow_pending").unwrap_or("-");
    let max_pending = field(summary, marker, "overflow_max_pending").unwrap_or("-");
    let workers = field(summary, marker, "worker_count").unwrap_or("-");
    let capacity = field(summary, marker, "queue_capacity").unwrap_or("-");
    format!(
        "{guidance} Latest reason: {reason}; pending={pending}/{max_pending}, workers={workers}, queue_capacity={capacity}."
    )
}

pub fn runtime_doctor_profile_auth_recovery_next_step(summary: &RuntimeDoctorSummary) -> String {
    let failed = runtime_doctor_marker_count(summary, "profile_auth_recovery_failed") > 0;
    let marker = if failed {
        "profile_auth_recovery_failed"
    } else {
        "profile_auth_recovered"
    };
    let profile = field(summary, marker, "profile").unwrap_or("-");
    let route = field(summary, marker, "route").unwrap_or("-");
    if failed {
        let error = field(summary, marker, "error").unwrap_or("unknown_error");
        return format!(
            "Refresh credentials for profile {profile} with `prodex login --profile {profile}` and retry route {route}; latest recovery error: {error}."
        );
    }
    let source = field(summary, marker, "source").unwrap_or("-");
    let changed = field(summary, marker, "changed").unwrap_or("-");
    format!(
        "Auth recovered for profile {profile} on route {route} via {source} (changed={changed}); if this repeats, restart active sessions after login refresh."
    )
}

pub fn runtime_doctor_persistence_backpressure_next_step(summary: &RuntimeDoctorSummary) -> String {
    let mut message =
        "Reduce rapid rotation or continuation churn and wait for background persistence queues to drain."
            .to_owned();
    let state = summary.state_save_queue_backlog;
    let journal = summary.continuation_journal_save_backlog;
    if state.is_some() || journal.is_some() {
        message.push_str(" Latest backlog:");
        if let Some(state) = state {
            write!(message, " state={state}").expect("writing to a String cannot fail");
        }
        if let Some(journal) = journal {
            write!(message, " journal={journal}").expect("writing to a String cannot fail");
        }
        message.push('.');
    }
    if let Some(reason) = field(summary, "state_save_queue_backpressure", "reason")
        .or_else(|| field(summary, "continuation_journal_queue_backpressure", "reason"))
    {
        write!(message, " Latest reason: {reason}.").expect("writing to a String cannot fail");
    }
    message
}

pub fn runtime_doctor_sync_probe_skip_next_step(summary: &RuntimeDoctorSummary) -> String {
    let marker = "selection_skip_sync_probe";
    let route = field(summary, marker, "route").unwrap_or("unknown");
    let reason = field(summary, marker, "reason").unwrap_or("unknown_reason");
    let deferred = if let Some(jobs) = field(summary, marker, "cold_start_jobs") {
        format!("{jobs} cold-start job(s)")
    } else if let Some(profiles) = field(summary, marker, "cold_start_profiles") {
        format!("{profiles} cold-start profile(s)")
    } else {
        "cold-start work".to_owned()
    };
    format!(
        "Inspect `selection_skip_sync_probe`, `profile_probe_refresh_backpressure`, and `profile_probe_refresh_queued` markers for route {route}; pressure mode ({reason}) deferred {deferred}, so cold-start profiles may stay on stale quota data until background probes finish."
    )
}

pub fn runtime_doctor_probe_refresh_backpressure_next_step(
    summary: &RuntimeDoctorSummary,
) -> String {
    let marker = "profile_probe_refresh_backpressure";
    let mut message = "Let the background quota-refresh queue drain".to_owned();
    if let Some(profile) = field(summary, marker, "profile") {
        write!(message, " for profile {profile}").expect("writing to a String cannot fail");
    }
    message.push_str(" before expecting cold-start profiles to become selectable again.");
    if let Some(backlog) = runtime_doctor_marker_last_usize_field(summary, marker, "backlog")
        .or(summary.profile_probe_refresh_backlog)
    {
        write!(message, " Latest probe backlog: {backlog}.")
            .expect("writing to a String cannot fail");
    }
    message
}

pub fn runtime_doctor_transport_backoff_next_step(summary: &RuntimeDoctorSummary) -> String {
    let scope = [
        "profile_transport_backoff",
        "profile_transport_failure",
        "stream_read_error",
        "upstream_connect_timeout",
        "upstream_connect_error",
        "upstream_connect_dns_error",
        "upstream_tls_handshake_error",
    ]
    .into_iter()
    .find_map(|marker| runtime_doctor_marker_scope(summary, marker, "profile", "route"))
    .unwrap_or_else(|| "affected route".to_owned());
    let reason = runtime_doctor_top_facet(summary, "reason");
    let reason = reason
        .as_deref()
        .unwrap_or("inspect latest transport marker");
    format!(
        "Inspect network/proxy and upstream transport markers for {scope}; wait for short transport backoff to expire before retrying fresh work. Top reason: {reason}."
    )
}

pub fn runtime_doctor_quota_pressure_next_step(summary: &RuntimeDoctorSummary) -> String {
    if runtime_doctor_marker_count(summary, "selection_skip_sync_probe") > 0 {
        return runtime_doctor_sync_probe_skip_next_step(summary);
    }
    if runtime_doctor_marker_count(summary, "profile_probe_refresh_backpressure") > 0 {
        return runtime_doctor_probe_refresh_backpressure_next_step(summary);
    }
    let (mut message, ending) = if summary.quota_freshness_pressure == "stale_risk" {
        (
            "Refresh quota visibility with `prodex quota --all --once` and let background probes drain".to_owned(),
            " before retrying selection-heavy work.",
        )
    } else {
        (
            "Wait for quota reset or use another eligible profile".to_owned(),
            "; verify current limits with `prodex quota --all --once`.",
        )
    };
    if let Some(profile) = [
        "quota_blocked",
        "responses_pre_send_skip",
        "websocket_pre_send_skip",
    ]
    .into_iter()
    .find_map(|marker| field(summary, marker, "profile"))
    {
        write!(message, " for profile {profile}").expect("writing to a String cannot fail");
    }
    message.push_str(ending);
    message
}

pub fn runtime_doctor_precommit_budget_next_step(summary: &RuntimeDoctorSummary) -> String {
    let route = [
        "precommit_budget_exhausted",
        "compact_precommit_budget_exhausted",
        "compact_exit_precommit_budget_exhausted",
    ]
    .into_iter()
    .find_map(|marker| field(summary, marker, "route"))
    .unwrap_or("affected route");
    if [
        "compact_precommit_budget_exhausted",
        "compact_exit_precommit_budget_exhausted",
        "compact_candidate_exhausted",
        "compact_exit_candidate_exhausted",
    ]
    .into_iter()
    .any(|marker| runtime_doctor_marker_count(summary, marker) > 0)
    {
        return format!(
            "Reduce fresh compact volume on {route} or wait for quota/backoff pressure to clear before retrying compact."
        );
    }
    format!(
        "Inspect selection skip, quota, and transport backoff markers for {route}; retry after an eligible profile becomes available."
    )
}

#[cfg(test)]
#[path = "../../tests/src/next_steps_expected.rs"]
mod expected_tests;
