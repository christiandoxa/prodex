use prodex_mojo_core::rich::*;
use std::collections::BTreeMap;
use std::str::FromStr;

use crate::RuntimeDoctorSummary;

use super::super::marker_accessors::*;
use super::runtime_doctor_top_facet;

fn add_failure_count(totals: &mut BTreeMap<&'static str, usize>, class: i64, amount: usize) {
    let label = match class {
        RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_ADMISSION => "admission",
        RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_AUTH => "auth",
        RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_CONTINUATION => "continuation",
        RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_PERSISTENCE => "persistence",
        RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_QUOTA => "quota",
        RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_TRANSPORT => "transport",
        RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_NONE => return,
        _ => unreachable!("validated marker failure class"),
    };
    let count = totals.entry(label).or_insert(0);
    *count = count.saturating_add(amount);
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
        let semantics = runtime_doctor_marker_semantics(marker)
            .expect("Mojo runtime-doctor marker semantics returned invalid output");
        let total = match semantics.selection_bucket {
            RUNTIME_DOCTOR_MARKER_SELECTION_PICKED => Some(&mut selection.picked),
            RUNTIME_DOCTOR_MARKER_SELECTION_KEPT => Some(&mut selection.kept),
            RUNTIME_DOCTOR_MARKER_SELECTION_SKIPPED => Some(&mut selection.skipped),
            RUNTIME_DOCTOR_MARKER_SELECTION_BLOCKED => Some(&mut selection.blocked),
            RUNTIME_DOCTOR_MARKER_SELECTION_NONE => None,
            _ => unreachable!("validated marker selection bucket"),
        };
        if let Some(total) = total {
            *total = total.saturating_add(count);
        }
        add_failure_count(&mut failures, semantics.failure_class, count);
    }

    // The reason facet contributes to the quota failure class and marker total.
    if quota_floor > 0 {
        let count = summary
            .marker_counts
            .entry(QUOTA_FLOOR.to_owned())
            .or_insert(0);
        *count = count.saturating_add(quota_floor);
        let semantics = runtime_doctor_marker_semantics(QUOTA_FLOOR)
            .expect("Mojo runtime-doctor marker semantics returned invalid output");
        add_failure_count(&mut failures, semantics.failure_class, quota_floor);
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
