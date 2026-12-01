use std::collections::BTreeMap;

use crate::RuntimeDoctorSummary;
use crate::diagnosis::runtime_doctor_marker_count;

const COMPACT_EXIT_MARKERS: &[(&str, &[&str])] = &[
    (
        "candidate_exhausted",
        &[
            "compact_candidate_exhausted",
            "compact_exit_candidate_exhausted",
        ],
    ),
    (
        "committed",
        &["compact_committed", "compact_exit_committed"],
    ),
    (
        "committed_owner",
        &["compact_committed_owner", "compact_exit_committed_owner"],
    ),
    (
        "followup_owner",
        &["compact_followup_owner", "compact_exit_followup_owner"],
    ),
    (
        "lineage_released",
        &["compact_lineage_released", "compact_exit_lineage_released"],
    ),
    (
        "owner_retry",
        &[
            "compact_overload_conservative_retry",
            "compact_exit_overload_conservative_retry",
        ],
    ),
    (
        "precommit_budget",
        &[
            "compact_precommit_budget_exhausted",
            "compact_exit_precommit_budget_exhausted",
        ],
    ),
    (
        "pressure_shed",
        &["compact_pressure_shed", "compact_exit_pressure_shed"],
    ),
    (
        "quota_misc",
        &[
            "compact_quota_unclassified",
            "compact_exit_quota_unclassified",
        ],
    ),
    (
        "retryable_failure",
        &[
            "compact_retryable_failure",
            "compact_exit_retryable_failure",
        ],
    ),
    ("transport_failure", &["compact_transport_failure"]),
];

pub(super) fn runtime_doctor_has_compact_exit(summary: &RuntimeDoctorSummary) -> bool {
    COMPACT_EXIT_MARKERS.iter().any(|(_, markers)| {
        markers
            .iter()
            .any(|marker| runtime_doctor_marker_count(summary, marker) > 0)
    })
}

pub(super) fn runtime_doctor_compact_exit_counts(
    summary: &RuntimeDoctorSummary,
) -> BTreeMap<String, usize> {
    COMPACT_EXIT_MARKERS
        .iter()
        .filter_map(|(label, markers)| {
            let total = markers
                .iter()
                .map(|marker| runtime_doctor_marker_count(summary, marker))
                .fold(0_usize, usize::saturating_add);
            (total > 0).then(|| ((*label).to_owned(), total))
        })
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
