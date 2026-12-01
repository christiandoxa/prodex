use std::collections::BTreeMap;

use crate::RuntimeDoctorSummary;

pub(super) fn runtime_doctor_compact_exit_counts(
    summary: &RuntimeDoctorSummary,
) -> BTreeMap<String, usize> {
    let mut totals = BTreeMap::new();
    for (marker, &count) in &summary.marker_counts {
        let label = match marker.as_str() {
            "compact_candidate_exhausted" | "compact_exit_candidate_exhausted" => {
                "candidate_exhausted"
            }
            "compact_committed" | "compact_exit_committed" => "committed",
            "compact_committed_owner" | "compact_exit_committed_owner" => "committed_owner",
            "compact_followup_owner" | "compact_exit_followup_owner" => "followup_owner",
            "compact_lineage_released" | "compact_exit_lineage_released" => "lineage_released",
            "compact_overload_conservative_retry" | "compact_exit_overload_conservative_retry" => {
                "owner_retry"
            }
            "compact_precommit_budget_exhausted" | "compact_exit_precommit_budget_exhausted" => {
                "precommit_budget"
            }
            "compact_pressure_shed" | "compact_exit_pressure_shed" => "pressure_shed",
            "compact_quota_unclassified" | "compact_exit_quota_unclassified" => "quota_misc",
            "compact_retryable_failure" | "compact_exit_retryable_failure" => "retryable_failure",
            "compact_transport_failure" => "transport_failure",
            _ => continue,
        };
        if count > 0 {
            let total = totals.entry(label).or_insert(0_usize);
            *total = total.saturating_add(count);
        }
    }
    totals
        .into_iter()
        .map(|(label, count)| (label.to_owned(), count))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_exit_aliases_saturate_and_keep_the_transport_marker_spelling() {
        let summary = RuntimeDoctorSummary {
            marker_counts: BTreeMap::from([
                ("compact_committed".into(), usize::MAX),
                ("compact_exit_committed".into(), 1),
                ("compact_transport_failure".into(), 2),
                ("compact_exit_transport_failure".into(), 5),
                ("compact_exit_followup_owner".into(), 0),
            ]),
            ..RuntimeDoctorSummary::default()
        };
        assert_eq!(
            runtime_doctor_compact_exit_counts(&summary),
            BTreeMap::from([
                ("committed".into(), usize::MAX),
                ("transport_failure".into(), 2),
            ]),
        );
    }
}
