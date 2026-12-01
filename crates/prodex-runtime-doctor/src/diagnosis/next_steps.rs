use super::marker_accessors::{
    runtime_doctor_marker_last_field as field, runtime_doctor_marker_last_usize_field,
    runtime_doctor_marker_scope,
};
use super::{RuntimeDoctorSummary, runtime_doctor_top_facet};
use crate::suggestions::runtime_doctor_plan_input;
use prodex_mojo_core::rich::*;
use std::fmt::Write as _;

fn plan(summary: &RuntimeDoctorSummary, operation: i64) -> RuntimeDoctorPlan {
    runtime_doctor_plan(runtime_doctor_plan_input(summary, operation))
        .expect("Mojo runtime-doctor plan returned invalid output")
}

fn selected_marker(marker: i64) -> &'static str {
    match marker {
        RUNTIME_DOCTOR_PLAN_MARKER_WEBSOCKET_REJECTED => "websocket_connect_overflow_rejected",
        RUNTIME_DOCTOR_PLAN_MARKER_WEBSOCKET_REJECT => "websocket_connect_overflow_reject",
        RUNTIME_DOCTOR_PLAN_MARKER_WEBSOCKET_ENQUEUE => "websocket_connect_overflow_enqueue",
        RUNTIME_DOCTOR_PLAN_MARKER_WEBSOCKET_DISPATCH => "websocket_connect_overflow_dispatch",
        RUNTIME_DOCTOR_PLAN_MARKER_AUTH_FAILED => "profile_auth_recovery_failed",
        RUNTIME_DOCTOR_PLAN_MARKER_AUTH_RECOVERED => "profile_auth_recovered",
        _ => "websocket_connect_overflow_dispatch",
    }
}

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
    if plan(summary, RUNTIME_DOCTOR_PLAN_OP_PREVIOUS_RESPONSE).detail
        == RUNTIME_DOCTOR_PLAN_NEXT_CONTEXT_DEPENDENT
    {
        return format!(
            "Inspect `previous_response_not_found`, affinity bindings, and owning-profile chain markers before retrying; Prodex failed closed because this follow-up is context-dependent and cannot be replayed safely. Start a fresh turn only if context continuity can be abandoned. Latest guard: {reason}."
        );
    }
    format!(
        "Inspect `previous_response_not_found` and `chain_dead_upstream_confirmed` for the owning context before retrying; fail-closed stale continuation handling blocks fresh replay when continuity is unverified. Start a fresh turn instead of forcing rotation if the owner cannot be recovered. Latest guard: {reason}."
    )
}

pub fn runtime_doctor_compact_final_failure_next_step(summary: &RuntimeDoctorSummary) -> String {
    let detail = plan(summary, RUNTIME_DOCTOR_PLAN_OP_COMPACT_FINAL_FAILURE).detail;
    let (mut message, ending) = match detail {
        RUNTIME_DOCTOR_PLAN_NEXT_COMPACT_PRESSURE => {
            return "Reduce fresh compact volume or wait for continuation-heavy traffic to drain before retrying compact.".to_owned();
        }
        RUNTIME_DOCTOR_PLAN_NEXT_COMPACT_QUOTA => (
            "Inspect compact budget and candidate-exhausted markers".to_owned(),
            ", then retry after compact quota refreshes or another profile becomes eligible.",
        ),
        RUNTIME_DOCTOR_PLAN_NEXT_COMPACT_OVERLOAD => (
            "Inspect compact overload and backoff markers".to_owned(),
            ", then retry after the local pressure clears.",
        ),
        RUNTIME_DOCTOR_PLAN_NEXT_COMPACT_TRANSPORT => (
            "Inspect compact transport markers".to_owned(),
            "; Prodex backed off the failing route, so retry after short transport backoff or let a fresh compact select another eligible profile.",
        ),
        RUNTIME_DOCTOR_PLAN_NEXT_COMPACT_INFLIGHT => (
            "Wait for in-flight compact work to drain".to_owned(),
            " before retrying.",
        ),
        _ => {
            let exit = field(summary, "compact_final_failure", "exit").unwrap_or("-");
            (
                format!("Inspect compact exit markers around `{exit}`"),
                " and retry after the blocking condition clears.",
            )
        }
    };
    if let Some(profile) = field(summary, "compact_final_failure", "profile") {
        write!(message, " on profile {profile}").expect("writing to a String cannot fail");
    }
    message.push_str(ending);
    message
}

pub fn runtime_doctor_lane_pressure_next_step(summary: &RuntimeDoctorSummary) -> String {
    let marker = "runtime_proxy_lane_limit_reached";
    let lane = field(summary, marker, "lane").unwrap_or("unknown");
    let mut message = if plan(summary, RUNTIME_DOCTOR_PLAN_OP_LANE_PRESSURE).detail
        == RUNTIME_DOCTOR_PLAN_NEXT_LANE_RESPONSES
    {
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
    let selection = plan(summary, RUNTIME_DOCTOR_PLAN_OP_WEBSOCKET_CONNECT);
    let marker = selected_marker(selection.selected_marker);
    let guidance = match selection.detail {
        RUNTIME_DOCTOR_PLAN_NEXT_WEBSOCKET_REJECTED => {
            "Reduce concurrent websocket session starts or wait for websocket connect workers to drain before retrying."
        }
        RUNTIME_DOCTOR_PLAN_NEXT_WEBSOCKET_DISPATCH => {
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
    let selection = plan(summary, RUNTIME_DOCTOR_PLAN_OP_PROFILE_AUTH);
    let marker = selected_marker(selection.selected_marker);
    let profile = field(summary, marker, "profile").unwrap_or("-");
    let route = field(summary, marker, "route").unwrap_or("-");
    if selection.detail == RUNTIME_DOCTOR_PLAN_NEXT_AUTH_FAILED {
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
    let detail = plan(summary, RUNTIME_DOCTOR_PLAN_OP_QUOTA).detail;
    let (mut message, ending) = match detail {
        RUNTIME_DOCTOR_PLAN_NEXT_QUOTA_SYNC => return runtime_doctor_sync_probe_skip_next_step(summary),
        RUNTIME_DOCTOR_PLAN_NEXT_QUOTA_PROBE => return runtime_doctor_probe_refresh_backpressure_next_step(summary),
        RUNTIME_DOCTOR_PLAN_NEXT_QUOTA_STALE => (
            "Refresh quota visibility with `prodex quota --all --once` and let background probes drain".to_owned(),
            " before retrying selection-heavy work.",
        ),
        _ => (
            "Wait for quota reset or use another eligible profile".to_owned(),
            "; verify current limits with `prodex quota --all --once`.",
        ),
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
    if plan(summary, RUNTIME_DOCTOR_PLAN_OP_PRECOMMIT).detail
        == RUNTIME_DOCTOR_PLAN_NEXT_PRECOMMIT_COMPACT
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
