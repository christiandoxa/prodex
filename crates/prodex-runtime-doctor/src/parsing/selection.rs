use std::collections::BTreeMap;

use crate::RuntimeDoctorSummary;
use crate::markers::{SelectionBucket, selection_bucket};

use super::request_timeline::runtime_doctor_request_timeline_detail;

pub(super) fn runtime_doctor_record_selection_summary(
    summary: &mut RuntimeDoctorSummary,
    marker: &str,
    fields: &BTreeMap<String, String>,
) {
    let (profiles, routes, rejection) = match selection_bucket(marker) {
        Some(SelectionBucket::Picked | SelectionBucket::Kept) => (
            &mut summary.selection_summary.selected_profiles,
            &mut summary.selection_summary.selected_routes,
            None,
        ),
        Some(SelectionBucket::Skipped | SelectionBucket::Blocked) => {
            // The first present field wins, including an empty value.
            let reason = ["reason", "outcome", "event", "status"]
                .into_iter()
                .find_map(|key| fields.get(key).map(String::as_str))
                .unwrap_or(marker);
            (
                &mut summary.selection_summary.rejected_profiles,
                &mut summary.selection_summary.rejected_routes,
                Some(reason),
            )
        }
        None => return,
    };
    if let Some(profile) = fields.get("profile").filter(|value| !value.is_empty()) {
        *profiles.entry(profile.clone()).or_insert(0) += 1;
    }
    if let Some(route) = fields.get("route").filter(|value| !value.is_empty()) {
        *routes.entry(route.clone()).or_insert(0) += 1;
    }

    if let Some(reason) = rejection {
        *summary
            .selection_summary
            .rejection_reasons
            .entry(reason.to_string())
            .or_insert(0) += 1;
    }

    let detail = runtime_doctor_request_timeline_detail(fields);
    summary.selection_summary.latest_decision = Some(if detail.is_empty() {
        marker.to_owned()
    } else {
        format!("{marker} {detail}")
    });
}

#[cfg(all(test, feature = "runtime-log-mojo"))]
mod expected_marker_buckets {
    use super::*;

    #[test]
    fn selection_summary_counts_and_rejection_reason_priority() {
        let mut summary = RuntimeDoctorSummary::default();
        runtime_doctor_record_selection_summary(
            &mut summary,
            "selection_pick",
            &BTreeMap::from([
                ("profile".to_string(), "alpha".to_string()),
                ("route".to_string(), "responses".to_string()),
            ]),
        );
        assert_eq!(
            summary.selection_summary.latest_decision.as_deref(),
            Some("selection_pick profile=alpha route=responses"),
        );
        runtime_doctor_record_selection_summary(
            &mut summary,
            "selection_keep_current",
            &BTreeMap::from([("profile".to_string(), "alpha".to_string())]),
        );
        runtime_doctor_record_selection_summary(
            &mut summary,
            "selection_skip_current",
            &BTreeMap::from([
                ("profile".to_string(), "beta".to_string()),
                ("reason".to_string(), "".to_string()),
                ("outcome".to_string(), "not chosen".to_string()),
            ]),
        );
        runtime_doctor_record_selection_summary(
            &mut summary,
            "selection_skip_affinity",
            &BTreeMap::from([
                ("route".to_string(), "compact".to_string()),
                ("outcome".to_string(), "filtered".to_string()),
                ("event".to_string(), "wrong_event".to_string()),
            ]),
        );
        runtime_doctor_record_selection_summary(
            &mut summary,
            "local_selection_blocked",
            &BTreeMap::from([
                ("event".to_string(), "auth".to_string()),
                ("status".to_string(), "denied".to_string()),
            ]),
        );
        runtime_doctor_record_selection_summary(
            &mut summary,
            "precommit_budget_exhausted",
            &BTreeMap::from([("status".to_string(), "maxed".to_string())]),
        );
        runtime_doctor_record_selection_summary(
            &mut summary,
            "compact_candidate_exhausted",
            &BTreeMap::new(),
        );
        let previous_latest = summary.selection_summary.latest_decision.clone();
        runtime_doctor_record_selection_summary(
            &mut summary,
            "first_upstream_chunk",
            &BTreeMap::from([("reason".to_string(), "ignored".to_string())]),
        );

        assert_eq!(
            summary.selection_summary.selected_profiles.get("alpha"),
            Some(&2)
        );
        assert_eq!(
            summary.selection_summary.selected_routes.get("responses"),
            Some(&1)
        );
        assert_eq!(
            summary.selection_summary.rejected_profiles.get("beta"),
            Some(&1)
        );
        assert_eq!(
            summary.selection_summary.rejected_routes.get("compact"),
            Some(&1)
        );
        for reason in [
            "",
            "filtered",
            "auth",
            "maxed",
            "compact_candidate_exhausted",
        ] {
            assert_eq!(
                summary.selection_summary.rejection_reasons.get(reason),
                Some(&1),
                "{reason:?}"
            );
        }
        assert_eq!(summary.selection_summary.rejection_reasons.len(), 5);
        assert_eq!(summary.selection_summary.latest_decision, previous_latest);
        assert_eq!(
            previous_latest.as_deref(),
            Some("compact_candidate_exhausted")
        );
    }

    #[test]
    fn selection_bucket_matches_fixed_cases() {
        for (bucket, markers) in [
            (Some(SelectionBucket::Picked), &["selection_pick"][..]),
            (
                Some(SelectionBucket::Kept),
                &["selection_keep_affinity", "selection_keep_current"][..],
            ),
            (
                Some(SelectionBucket::Skipped),
                &[
                    "selection_skip_current",
                    "selection_skip_affinity",
                    "selection_skip_sync_probe",
                ][..],
            ),
            (
                Some(SelectionBucket::Blocked),
                &[
                    "local_selection_blocked",
                    "responses_pre_send_skip",
                    "websocket_pre_send_skip",
                    "quota_critical_floor_before_send",
                    "precommit_budget_exhausted",
                    "compact_precommit_budget_exhausted",
                    "compact_candidate_exhausted",
                ][..],
            ),
        ] {
            for marker in markers {
                assert_eq!(selection_bucket(marker), bucket, "{marker}");
            }
        }
        for marker in ["selection_plan", "first_upstream_chunk", "unknown_marker"] {
            assert_eq!(selection_bucket(marker), None, "{marker}");
        }
    }
}
