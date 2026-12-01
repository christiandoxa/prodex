use std::collections::BTreeMap;
use std::str::FromStr;

use crate::RuntimeDoctorSummary;

use super::super::marker_accessors::*;
use super::runtime_doctor_top_facet;

fn runtime_doctor_marker_summary_counts(
    summary: &RuntimeDoctorSummary,
) -> prodex_mojo_core::rich::RuntimeDoctorMarkerSummaryCounts {
    prodex_mojo_core::rich::runtime_doctor_marker_summary_counts(
        summary
            .marker_counts
            .iter()
            .map(|(marker, count)| (marker.as_str(), *count)),
    )
    .expect("Mojo runtime-doctor summary counter returned invalid output")
}

fn runtime_doctor_failure_class_counts(
    counts: prodex_mojo_core::rich::RuntimeDoctorMarkerSummaryCounts,
) -> BTreeMap<String, usize> {
    [
        ("admission", counts.failure_admission),
        ("auth", counts.failure_auth),
        ("continuation", counts.failure_continuation),
        ("persistence", counts.failure_persistence),
        ("quota", counts.failure_quota),
        ("transport", counts.failure_transport),
    ]
    .into_iter()
    .filter(|(_, count)| *count > 0)
    .map(|(label, count)| (label.to_string(), count))
    .collect()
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
    let selection_counts = runtime_doctor_marker_summary_counts(summary);
    summary.selection_summary.picked = selection_counts.selection_picked;
    summary.selection_summary.kept = selection_counts.selection_kept;
    summary.selection_summary.skipped = selection_counts.selection_skipped;
    summary.selection_summary.blocked = selection_counts.selection_blocked;
    // Count quota-floor pre-send skips via the reason facet so the doctor keeps
    // exposing the hardening signal even though the runtime logs it as a reason,
    // not as a standalone marker.
    let quota_floor_before_send_count =
        runtime_doctor_facet_count(summary, "reason", "quota_critical_floor_before_send");
    if quota_floor_before_send_count > 0 {
        *summary
            .marker_counts
            .entry("quota_critical_floor_before_send".to_string())
            .or_insert(0) += quota_floor_before_send_count;
    }
    summary.compat_warning_count = runtime_doctor_marker_count(summary, "compat_warning");
    summary.top_client_family = runtime_doctor_top_facet(summary, "family");
    summary.top_client = runtime_doctor_top_facet(summary, "client");
    summary.top_tool_surface = runtime_doctor_top_facet(summary, "tool_surface");
    summary.top_compat_warning = runtime_doctor_top_facet(summary, "warning");
    summary.failure_class_counts =
        runtime_doctor_failure_class_counts(runtime_doctor_marker_summary_counts(summary));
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
}
