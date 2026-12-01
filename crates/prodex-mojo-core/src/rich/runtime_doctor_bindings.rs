//! Aggregate and rank runtime-doctor binding snapshots.

use crate::MojoError;
use std::cmp::Reverse;

const MAX_ROWS: usize = 1_000_000;
const MAX_PROFILES: usize = 1_000_000;
const MISSING_SAMPLE_LIMIT: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeDoctorBindingRow {
    pub profile_index: usize,
    /// 0 response, 1 session, 2 turn-state, 3 session-id.
    pub kind: i64,
    pub bound_at: i64,
    pub known_profile: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeDoctorBindingProfilePlan {
    /// Index in the lexical profile-name table supplied by the Rust host.
    pub name_index: usize,
    pub counts: [usize; 4],
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeDoctorBindingSourcePlan {
    pub by_kind: [usize; 4],
    pub total: usize,
    pub oldest_bound_at: Option<i64>,
    pub newest_bound_at: Option<i64>,
    pub missing_profile_bindings: usize,
    /// Source-record indices in the first-eight missing-binding order.
    pub missing_sample_indices: Vec<usize>,
    pub profiles: Vec<RuntimeDoctorBindingProfilePlan>,
}

/// Aggregate one binding source, ranking profiles by total and then by lexical name index.
pub fn runtime_doctor_binding_source_plan(
    rows: &[RuntimeDoctorBindingRow],
    profile_count: usize,
) -> Result<RuntimeDoctorBindingSourcePlan, MojoError> {
    if rows.len() > MAX_ROWS || profile_count > MAX_PROFILES {
        return Err(MojoError::Capacity);
    }
    let mut plan = RuntimeDoctorBindingSourcePlan {
        by_kind: [0; 4],
        total: rows.len(),
        oldest_bound_at: None,
        newest_bound_at: None,
        missing_profile_bindings: 0,
        missing_sample_indices: Vec::new(),
        profiles: (0..profile_count)
            .map(|name_index| RuntimeDoctorBindingProfilePlan {
                name_index,
                counts: [0; 4],
                total: 0,
            })
            .collect(),
    };
    for (index, row) in rows.iter().enumerate() {
        let profile = plan
            .profiles
            .get_mut(row.profile_index)
            .ok_or(MojoError::InvalidInput)?;
        let kind = usize::try_from(row.kind).map_err(|_| MojoError::InvalidInput)?;
        let count = profile
            .counts
            .get_mut(kind)
            .ok_or(MojoError::InvalidInput)?;
        *count += 1;
        profile.total += 1;
        plan.by_kind[kind] += 1;
        plan.oldest_bound_at = Some(
            plan.oldest_bound_at
                .map_or(row.bound_at, |oldest| oldest.min(row.bound_at)),
        );
        plan.newest_bound_at = Some(
            plan.newest_bound_at
                .map_or(row.bound_at, |newest| newest.max(row.bound_at)),
        );
        if !row.known_profile {
            plan.missing_profile_bindings += 1;
            if plan.missing_sample_indices.len() < MISSING_SAMPLE_LIMIT {
                plan.missing_sample_indices.push(index);
            }
        }
    }
    plan.profiles
        .sort_unstable_by_key(|profile| (Reverse(profile.total), profile.name_index));
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binding_reducer_preserves_counts_bounds_samples_and_tied_order() {
        let rows = [
            RuntimeDoctorBindingRow {
                profile_index: 0,
                kind: 0,
                bound_at: 5,
                known_profile: true,
            },
            RuntimeDoctorBindingRow {
                profile_index: 1,
                kind: 2,
                bound_at: -7,
                known_profile: false,
            },
            RuntimeDoctorBindingRow {
                profile_index: 1,
                kind: 0,
                bound_at: 9,
                known_profile: false,
            },
            RuntimeDoctorBindingRow {
                profile_index: 0,
                kind: 1,
                bound_at: 8,
                known_profile: true,
            },
        ];
        let plan = runtime_doctor_binding_source_plan(&rows, 2).unwrap();
        assert_eq!(plan.by_kind, [2, 1, 1, 0]);
        assert_eq!(plan.total, 4);
        assert_eq!(
            (plan.oldest_bound_at, plan.newest_bound_at),
            (Some(-7), Some(9))
        );
        assert_eq!(plan.missing_profile_bindings, 2);
        assert_eq!(plan.missing_sample_indices, [1, 2]);
        assert_eq!(
            plan.profiles,
            vec![
                RuntimeDoctorBindingProfilePlan {
                    name_index: 0,
                    counts: [1, 1, 0, 0],
                    total: 2
                },
                RuntimeDoctorBindingProfilePlan {
                    name_index: 1,
                    counts: [1, 0, 1, 0],
                    total: 2
                },
            ]
        );
        let empty = runtime_doctor_binding_source_plan(&[], 0).unwrap();
        assert_eq!((empty.oldest_bound_at, empty.newest_bound_at), (None, None));
        assert!(empty.profiles.is_empty());
    }

    #[test]
    fn binding_reducer_caps_missing_samples_and_reorders_by_count() {
        let rows = (0..12)
            .map(|i| RuntimeDoctorBindingRow {
                profile_index: if i < 9 { 2 } else { 0 },
                kind: 3,
                bound_at: i64::MIN + i,
                known_profile: false,
            })
            .collect::<Vec<_>>();
        let plan = runtime_doctor_binding_source_plan(&rows, 3).unwrap();
        assert_eq!(plan.missing_profile_bindings, 12);
        assert_eq!(plan.missing_sample_indices, (0..8).collect::<Vec<_>>());
        assert_eq!(
            plan.profiles
                .iter()
                .map(|row| row.name_index)
                .collect::<Vec<_>>(),
            [2, 0, 1]
        );
        assert_eq!(plan.oldest_bound_at, Some(i64::MIN));
        assert_eq!(plan.newest_bound_at, Some(i64::MIN + 11));
    }

    #[test]
    fn binding_reducer_rejects_invalid_rows_and_oversized_profile_tables() {
        let valid = RuntimeDoctorBindingRow {
            profile_index: 0,
            kind: 0,
            bound_at: 0,
            known_profile: true,
        };
        for invalid in [
            RuntimeDoctorBindingRow {
                profile_index: 1,
                ..valid
            },
            RuntimeDoctorBindingRow { kind: 4, ..valid },
            RuntimeDoctorBindingRow { kind: -1, ..valid },
        ] {
            assert_eq!(
                runtime_doctor_binding_source_plan(&[valid, invalid], 1),
                Err(MojoError::InvalidInput)
            );
        }
        assert_eq!(
            runtime_doctor_binding_source_plan(&[], MAX_PROFILES + 1),
            Err(MojoError::Capacity)
        );
    }
}
