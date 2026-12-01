use std::collections::BTreeMap;
use std::str::FromStr;

use crate::RuntimeDoctorSummary;
use crate::markers::{SelectionBucket, selection_bucket};

use super::super::marker_accessors::*;
use super::runtime_doctor_top_facet;

fn failure_class(marker: &str) -> Option<&'static str> {
    match marker {
        "runtime_proxy_queue_overloaded"
        | "runtime_proxy_active_limit_reached"
        | "runtime_proxy_lane_limit_reached"
        | "runtime_proxy_overload_backoff"
        | "runtime_proxy_admission_wait_started"
        | "runtime_proxy_admission_wait_exhausted"
        | "runtime_proxy_queue_wait_started"
        | "runtime_proxy_queue_wait_exhausted"
        | "profile_inflight_saturated"
        | "websocket_connect_overflow_reject"
        | "websocket_connect_overflow_rejected"
        | "compact_precommit_budget_exhausted"
        | "compact_candidate_exhausted" => Some("admission"),
        "profile_auth_recovery_failed"
        | "profile_auth_proactive_sync_failed"
        | "local_rewrite_provider_auth_failure" => Some("auth"),
        "previous_response_not_found"
        | "previous_response_negative_cache"
        | "previous_response_fresh_fallback"
        | "chain_retried_owner"
        | "chain_dead_upstream_confirmed"
        | "stale_continuation"
        | "previous_response_fresh_fallback_blocked"
        | "compact_fresh_fallback_blocked"
        | "compact_pressure_shed" => Some("continuation"),
        "state_save_error"
        | "state_save_queue_backpressure"
        | "state_save_skipped"
        | "continuation_journal_save_error"
        | "continuation_journal_queue_backpressure" => Some("persistence"),
        "profile_retry_backoff"
        | "profile_transport_backoff"
        | "profile_circuit_open"
        | "profile_circuit_half_open_probe"
        | "profile_health"
        | "profile_latency"
        | "profile_bad_pairing"
        | "profile_quota_quarantine"
        | "profile_auth_backoff"
        | "profile_probe_refresh_error"
        | "profile_probe_refresh_panic"
        | "profile_probe_refresh_backpressure"
        | "selection_skip_sync_probe"
        | "runtime_proxy_sync_probe_pressure_pause"
        | "local_selection_blocked"
        | "responses_pre_send_skip"
        | "websocket_pre_send_skip"
        | "quota_blocked"
        | "quota_critical_floor_before_send"
        | "upstream_usage_limit_passthrough"
        | "upstream_overload_passthrough"
        | "upstream_overloaded"
        | "compact_retryable_failure"
        | "compact_overload_conservative_retry"
        | "compact_quota_unclassified"
        | "local_rewrite_gemini_quota_rotate"
        | "local_rewrite_gemini_rate_limit_retry"
        | "local_rewrite_gemini_quota_status_unavailable" => Some("quota"),
        "upstream_connect_timeout"
        | "upstream_connect_dns_error"
        | "upstream_tls_handshake_error"
        | "upstream_connect_error"
        | "upstream_connect_http"
        | "upstream_close_before_completed"
        | "upstream_connection_closed"
        | "upstream_read_error"
        | "upstream_send_error"
        | "upstream_stream_error"
        | "profile_transport_failure"
        | "stream_read_error"
        | "local_writer_error"
        | "websocket_precommit_frame_timeout"
        | "websocket_precommit_hold_timeout"
        | "websocket_dns_resolve_timeout"
        | "websocket_dns_overflow_enqueue"
        | "websocket_dns_overflow_dispatch"
        | "websocket_dns_overflow_reject"
        | "websocket_connect_local_pressure"
        | "websocket_connect_overflow_enqueue"
        | "websocket_connect_overflow_dispatch"
        | "local_rewrite_gemini_invalid_stream_retry"
        | "local_rewrite_gemini_invalid_stream_model_fallback"
        | "local_rewrite_gemini_live_error"
        | "local_rewrite_gemini_live_sidecar_error"
        | "local_rewrite_gemini_live_sidecar_accept_error"
        | "local_rewrite_gemini_live_sidecar_session_error" => Some("transport"),
        _ => None,
    }
}

fn add_failure_count(totals: &mut BTreeMap<&'static str, usize>, marker: &str, amount: usize) {
    if let Some(label) = failure_class(marker) {
        let count = totals.entry(label).or_insert(0);
        *count = count.saturating_add(amount);
    }
}

fn update_marker_totals(summary: &mut RuntimeDoctorSummary) {
    const QUOTA_FLOOR: &str = "quota_critical_floor_before_send";
    let quota_floor = runtime_doctor_facet_count(summary, "reason", QUOTA_FLOOR);
    let selection = &mut summary.selection_summary;
    selection.picked = 0;
    selection.kept = 0;
    selection.skipped = 0;
    selection.blocked = 0;
    let mut failures = BTreeMap::new();
    for (marker, &count) in &summary.marker_counts {
        if count == 0 {
            continue;
        }
        let total = match selection_bucket(marker) {
            Some(SelectionBucket::Picked) => Some(&mut selection.picked),
            Some(SelectionBucket::Kept) => Some(&mut selection.kept),
            Some(SelectionBucket::Skipped) => Some(&mut selection.skipped),
            Some(SelectionBucket::Blocked) => Some(&mut selection.blocked),
            None => None,
        };
        if let Some(total) = total {
            *total = total.saturating_add(count);
        }
        add_failure_count(&mut failures, marker, count);
    }

    // The reason facet contributes to the quota failure class and marker total.
    if quota_floor > 0 {
        let count = summary
            .marker_counts
            .entry(QUOTA_FLOOR.to_owned())
            .or_insert(0);
        *count = count.saturating_add(quota_floor);
        add_failure_count(&mut failures, QUOTA_FLOOR, quota_floor);
    }
    summary.failure_class_counts = failures
        .into_iter()
        .map(|(label, count)| (label.to_owned(), count))
        .collect();
}

fn first_log_metric<T: FromStr>(
    summary: &RuntimeDoctorSummary,
    field: &str,
    markers: &[&str],
) -> Option<T> {
    markers.iter().find_map(|&marker| {
        runtime_doctor_marker_last_field(summary, marker, field)?
            .parse()
            .ok()
    })
}

pub fn runtime_doctor_finalize_log_summary(summary: &mut RuntimeDoctorSummary) {
    summary.state_save_queue_backlog = first_log_metric(
        summary,
        "backlog",
        &["state_save_queue_backpressure", "state_save_queued"],
    );
    summary.state_save_lag_ms = first_log_metric(
        summary,
        "lag_ms",
        &["state_save_ok", "state_save_skipped", "state_save_error"],
    );
    summary.continuation_journal_save_backlog = first_log_metric(
        summary,
        "backlog",
        &[
            "continuation_journal_queue_backpressure",
            "continuation_journal_save_queued",
        ],
    );
    summary.continuation_journal_save_lag_ms = first_log_metric(
        summary,
        "lag_ms",
        &[
            "continuation_journal_save_ok",
            "continuation_journal_save_error",
        ],
    );
    summary.profile_probe_refresh_backlog = first_log_metric(
        summary,
        "backlog",
        &[
            "profile_probe_refresh_backpressure",
            "profile_probe_refresh_queued",
        ],
    );
    summary.profile_probe_refresh_lag_ms = first_log_metric(
        summary,
        "lag_ms",
        &["profile_probe_refresh_ok", "profile_probe_refresh_error"],
    );
    update_marker_totals(summary);
    summary.compat_warning_count = runtime_doctor_marker_count(summary, "compat_warning");
    summary.top_client_family = runtime_doctor_top_facet(summary, "family");
    summary.top_client = runtime_doctor_top_facet(summary, "client");
    summary.top_tool_surface = runtime_doctor_top_facet(summary, "tool_surface");
    summary.top_compat_warning = runtime_doctor_top_facet(summary, "warning");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marker_field(summary: &mut RuntimeDoctorSummary, marker: &str, field: &str, value: &str) {
        summary
            .marker_last_fields
            .entry(marker.to_owned())
            .or_default()
            .insert(field.to_owned(), value.to_owned());
    }

    #[test]
    fn final_log_summary_decodes_and_selects_metric_sources() {
        let mut summary = RuntimeDoctorSummary::default();
        marker_field(
            &mut summary,
            "state_save_queue_backpressure",
            "backlog",
            "-4",
        );
        marker_field(&mut summary, "state_save_queued", "backlog", "+0007");
        marker_field(
            &mut summary,
            "state_save_ok",
            "lag_ms",
            "18446744073709551616",
        );
        marker_field(&mut summary, "state_save_skipped", "lag_ms", "17");
        marker_field(&mut summary, "state_save_error", "lag_ms", "19");
        marker_field(
            &mut summary,
            "continuation_journal_queue_backpressure",
            "backlog",
            "0",
        );
        marker_field(
            &mut summary,
            "continuation_journal_save_queued",
            "backlog",
            "99",
        );
        marker_field(&mut summary, "continuation_journal_save_ok", "lag_ms", " ");
        marker_field(
            &mut summary,
            "continuation_journal_save_error",
            "lag_ms",
            "18446744073709551615",
        );
        marker_field(
            &mut summary,
            "profile_probe_refresh_backpressure",
            "backlog",
            "🧭",
        );
        marker_field(&mut summary, "profile_probe_refresh_queued", "backlog", "3");
        marker_field(&mut summary, "profile_probe_refresh_ok", "lag_ms", "26");
        marker_field(&mut summary, "profile_probe_refresh_error", "lag_ms", "500");

        runtime_doctor_finalize_log_summary(&mut summary);
        assert_eq!(summary.state_save_queue_backlog, Some(7));
        assert_eq!(summary.state_save_lag_ms, Some(17));
        assert_eq!(summary.continuation_journal_save_backlog, Some(0));
        assert_eq!(summary.continuation_journal_save_lag_ms, Some(u64::MAX));
        assert_eq!(summary.profile_probe_refresh_backlog, Some(3));
        assert_eq!(summary.profile_probe_refresh_lag_ms, Some(26));
        assert!(summary.failure_class_counts.is_empty());
    }

    #[test]
    fn final_log_summary_keeps_missing_numeric_fields_absent() {
        let mut summary = RuntimeDoctorSummary::default();
        runtime_doctor_finalize_log_summary(&mut summary);
        assert_eq!(summary.state_save_queue_backlog, None);
        assert_eq!(summary.state_save_lag_ms, None);
        assert_eq!(summary.continuation_journal_save_backlog, None);
        assert_eq!(summary.continuation_journal_save_lag_ms, None);
        assert_eq!(summary.profile_probe_refresh_backlog, None);
        assert_eq!(summary.profile_probe_refresh_lag_ms, None);
    }
    #[test]
    fn marker_totals_hold_at_host_limits_and_keep_the_synthetic_floor_out_of_selection() {
        let mut summary = RuntimeDoctorSummary {
            marker_counts: BTreeMap::from([
                ("selection_keep_current".into(), usize::MAX),
                ("selection_keep_affinity".into(), 1),
                ("quota_blocked".into(), usize::MAX),
                ("quota_critical_floor_before_send".into(), 1),
            ]),
            facet_counts: BTreeMap::from([(
                "reason".into(),
                BTreeMap::from([("quota_critical_floor_before_send".into(), 2)]),
            )]),
            ..RuntimeDoctorSummary::default()
        };
        runtime_doctor_finalize_log_summary(&mut summary);
        assert_eq!(summary.selection_summary.kept, usize::MAX);
        assert_eq!(summary.selection_summary.blocked, 1);
        assert_eq!(summary.failure_class_counts.get("quota"), Some(&usize::MAX));
        assert_eq!(
            summary
                .marker_counts
                .get("quota_critical_floor_before_send"),
            Some(&3)
        );
    }
}
