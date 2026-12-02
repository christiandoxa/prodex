use crate::KernelError;

mod route;
pub use route::*;

const ROUTE_RESPONSES: u8 = 0;
const ROUTE_COMPACT: u8 = 1;
const ROUTE_WEBSOCKET: u8 = 2;
const ROUTE_STANDARD: u8 = 3;
const RUNTIME_STATE_DUE_JOBS_MAX: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeStateMutationPolicy {
    pub state_section: u8,
    pub continuations: bool,
    pub profile_scores: bool,
    pub usage_snapshots: bool,
    pub backoffs: bool,
    pub requires_continuation_journal: bool,
    pub hot_continuation_state: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeBackgroundQueuePlan {
    pub backlog: usize,
    pub pressure_active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeAdmissionPlan {
    Allow {
        next_active: usize,
        next_lane_active: usize,
        bypassed_lane_limit: bool,
    },
    GlobalLimit {
        active: usize,
        limit: usize,
    },
    LaneLimit {
        active: usize,
        limit: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeAdmissionReleasePlan {
    pub next: usize,
    pub underflow: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeStateSaveSectionsUnion {
    pub state_section: u8,
    pub flags: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeProfileInflightAcquirePlan {
    pub accepted: bool,
    pub next: usize,
    pub weight: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeProfileInflightReleasePlan {
    pub remaining: usize,
    pub count_before: usize,
    pub underflow: bool,
    pub weight: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeProxyAdmissionPolicy {
    pub background_queue_pressure_affects_route: bool,
    pub pressure_mode: bool,
    pub lane_limit_marks_global_overload: bool,
    pub shed_fresh_compact_request: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeProxyAdmissionAffinity {
    pub owned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeDueJobsPlan {
    pub due_indices: Vec<usize>,
    pub wait_nanos: Option<u64>,
}

fn checked_inflight_count(value: u64) -> Result<usize, KernelError> {
    // Counters saturate at u64::MAX before they are narrowed to the host word size.
    usize::try_from(value).map_err(|_| KernelError::InvalidOutput)
}

pub fn mutation_reason(kind: u8, value: Option<&str>) -> Result<String, KernelError> {
    const LABELS: [&str; 32] = [
        "full_state",
        "startup_audit",
        "startup_continuation_migration",
        "startup_backoff_soften",
        "response_ids",
        "previous_response_owner",
        "previous_response_negative_cache",
        "previous_response_release",
        "response_touch",
        "turn_state",
        "turn_state_touch",
        "session_id",
        "session_touch",
        "session_affinity_release",
        "compact_lineage",
        "compact_lineage_release",
        "compact_session_touch",
        "compact_turn_state_touch",
        "dead_response_binding_clear",
        "quota_release",
        "auth_failed_release",
        "continuation_stale",
        "profile_commit",
        "usage_snapshot",
        "profile_retry_backoff",
        "profile_transport_backoff",
        "profile_circuit_half_open_probe",
        "profile_health",
        "profile_circuit_clear",
        "profile_bad_pairing",
        "profile_auth_backoff",
        "profile_auth_backoff_cleared",
    ];
    let label = LABELS
        .get(usize::from(kind))
        .ok_or(KernelError::InvalidInput)?;
    if kind < 4 {
        Ok((*label).to_owned())
    } else {
        Ok(format!("{label}:{}", value.unwrap_or_default()))
    }
}

pub fn mutation_policy(kind: u8) -> Result<RuntimeStateMutationPolicy, KernelError> {
    let state_section = match kind {
        0..=2 | 20 => 2,
        4..=19 | 21 | 22 => 1,
        3 | 23..=31 => 0,
        _ => return Err(KernelError::InvalidInput),
    };
    let full_state = state_section == 2;
    Ok(RuntimeStateMutationPolicy {
        state_section,
        continuations: full_state || matches!(kind, 4..=19 | 21),
        profile_scores: full_state || matches!(kind, 4..=7 | 22 | 27..=31),
        usage_snapshots: full_state || matches!(kind, 23 | 24),
        backoffs: full_state || matches!(kind, 3 | 22..=28),
        requires_continuation_journal: matches!(kind, 4 | 5 | 7 | 9 | 11 | 13..=15 | 18..=20),
        hot_continuation_state: matches!(kind, 4 | 5 | 8..=12 | 14..=17),
    })
}

pub fn queue_pressure_active(
    backlogs: [usize; 3],
    thresholds: [usize; 3],
) -> Result<bool, KernelError> {
    Ok(backlogs
        .into_iter()
        .zip(thresholds)
        .any(|(backlog, threshold)| backlog >= threshold))
}

pub fn enqueue_backlog(pending_len_after_enqueue: usize) -> Result<usize, KernelError> {
    Ok(pending_len_after_enqueue.saturating_sub(1))
}

pub fn queue_threshold(queue_kind: u8, thresholds: [usize; 3]) -> Result<usize, KernelError> {
    thresholds
        .get(usize::from(queue_kind))
        .copied()
        .ok_or(KernelError::InvalidInput)
}

pub fn queue_enqueue_plan(
    queue_kind: u8,
    pending_len_after_enqueue: usize,
    thresholds: [usize; 3],
) -> Result<RuntimeBackgroundQueuePlan, KernelError> {
    let threshold = queue_threshold(queue_kind, thresholds)?;
    let backlog = enqueue_backlog(pending_len_after_enqueue)?;
    Ok(RuntimeBackgroundQueuePlan {
        backlog,
        pressure_active: backlog >= threshold,
    })
}

pub fn admission_plan(
    active: usize,
    active_limit: usize,
    lane_active: usize,
    lane_limit: usize,
    bypass_lane_limit: bool,
) -> Result<RuntimeAdmissionPlan, KernelError> {
    if active >= active_limit {
        return Ok(RuntimeAdmissionPlan::GlobalLimit {
            active,
            limit: active_limit,
        });
    }
    let lane_saturated = lane_active >= lane_limit;
    if lane_saturated && !bypass_lane_limit {
        return Ok(RuntimeAdmissionPlan::LaneLimit {
            active: lane_active,
            limit: lane_limit,
        });
    }
    Ok(RuntimeAdmissionPlan::Allow {
        next_active: active + 1,
        next_lane_active: checked_inflight_count((lane_active as u64).saturating_add(1))?,
        bypassed_lane_limit: lane_saturated,
    })
}

/// The decrement and underflow classification for admission permits.
/// The caller performs the atomic update and retries on contention.
pub fn admission_release_plan(current: usize) -> Result<RuntimeAdmissionReleasePlan, KernelError> {
    Ok(RuntimeAdmissionReleasePlan {
        next: current.saturating_sub(1),
        underflow: current == 0,
    })
}

/// Combine requested state-save sections and flags.
pub fn sections_union(
    left_state: u8,
    left_flags: u8,
    right_state: u8,
    right_flags: u8,
) -> Result<RuntimeStateSaveSectionsUnion, KernelError> {
    const FLAG_MASK: u8 = 0b1111;
    if left_state > 2 || right_state > 2 || (left_flags | right_flags) & !FLAG_MASK != 0 {
        return Err(KernelError::InvalidInput);
    }
    Ok(RuntimeStateSaveSectionsUnion {
        state_section: left_state.max(right_state),
        flags: left_flags | right_flags,
    })
}

pub fn profile_inflight_acquire_plan(
    current: usize,
    weight: usize,
    hard_limit: Option<usize>,
) -> Result<RuntimeProfileInflightAcquirePlan, KernelError> {
    let weight = weight.max(1);
    let next = (current as u64).saturating_add(weight as u64);
    let accepted = hard_limit.is_none_or(|limit| next <= limit as u64);
    Ok(RuntimeProfileInflightAcquirePlan {
        accepted,
        next: if accepted {
            checked_inflight_count(next)?
        } else {
            current
        },
        weight,
    })
}

pub fn profile_inflight_release_plan(
    current: Option<usize>,
    weight: usize,
) -> Result<RuntimeProfileInflightReleasePlan, KernelError> {
    let count_before = current.unwrap_or_default();
    let weight = weight.max(1);
    Ok(RuntimeProfileInflightReleasePlan {
        remaining: count_before.saturating_sub(weight),
        count_before,
        underflow: count_before < weight,
        weight,
    })
}

pub fn lane_limit(route_kind: u8, limits: [usize; 4]) -> Result<usize, KernelError> {
    limits
        .get(usize::from(route_kind))
        .copied()
        .ok_or(KernelError::InvalidInput)
}

pub fn runtime_proxy_admission_policy(
    route_kind: u8,
    local_overload_pressure: bool,
    background_queue_pressure: bool,
    session_profile_present: bool,
) -> Result<RuntimeProxyAdmissionPolicy, KernelError> {
    if route_kind > ROUTE_STANDARD {
        return Err(KernelError::InvalidInput);
    }
    let background_queue_pressure_affects_route =
        matches!(route_kind, ROUTE_COMPACT | ROUTE_STANDARD);
    let pressure_mode = local_overload_pressure
        || (background_queue_pressure_affects_route && background_queue_pressure);
    Ok(RuntimeProxyAdmissionPolicy {
        background_queue_pressure_affects_route,
        pressure_mode,
        lane_limit_marks_global_overload: route_kind == ROUTE_RESPONSES,
        shed_fresh_compact_request: pressure_mode && !session_profile_present,
    })
}

pub fn runtime_proxy_admission_affinity(
    route_kind: u8,
    previous_response_binding: bool,
    turn_state_binding: bool,
) -> Result<RuntimeProxyAdmissionAffinity, KernelError> {
    if route_kind > ROUTE_STANDARD {
        return Err(KernelError::InvalidInput);
    }
    Ok(RuntimeProxyAdmissionAffinity {
        owned: matches!(route_kind, ROUTE_RESPONSES | ROUTE_WEBSOCKET)
            && (previous_response_binding || turn_state_binding),
    })
}

/// Plan which scheduled jobs are ready, or the shortest wait for future jobs.
pub fn due_jobs_plan(ready_offsets: &[i64]) -> Result<RuntimeDueJobsPlan, KernelError> {
    if ready_offsets.len() > RUNTIME_STATE_DUE_JOBS_MAX {
        return Err(KernelError::InvalidInput);
    }
    let mut due_indices = Vec::new();
    let mut wait_nanos = u64::MAX;
    for (index, &offset) in ready_offsets.iter().enumerate() {
        if offset <= 0 {
            due_indices.push(index);
            wait_nanos = 0;
        } else {
            wait_nanos = wait_nanos.min(offset as u64);
        }
    }
    Ok(RuntimeDueJobsPlan {
        due_indices,
        wait_nanos: (wait_nanos != u64::MAX).then_some(wait_nanos),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admission_release_plan_preserves_underflow_and_exact_decrement() {
        let cases = [
            0,
            1,
            2,
            3,
            7,
            100,
            usize::MAX / 2,
            usize::MAX - 1,
            usize::MAX,
        ];
        for current in cases {
            assert_eq!(
                admission_release_plan(current),
                Ok(RuntimeAdmissionReleasePlan {
                    next: current.saturating_sub(1),
                    underflow: current == 0,
                }),
                "admission release at {current}"
            );
        }
        for current in 0..=2048 {
            let plan = admission_release_plan(current).unwrap();
            assert_eq!(plan.next, current.saturating_sub(1));
            assert_eq!(plan.underflow, current == 0);
        }
    }

    #[test]
    fn sections_union_preserves_all_state_and_flag_combinations() {
        for left_state in 0_u8..=2 {
            for right_state in 0_u8..=2 {
                for left_flags in 0_u8..=15 {
                    for right_flags in 0_u8..=15 {
                        let union =
                            sections_union(left_state, left_flags, right_state, right_flags)
                                .expect("all typed state sections must be accepted");
                        assert_eq!(union.state_section, left_state.max(right_state));
                        assert_eq!(union.flags, left_flags | right_flags);
                        assert_eq!(
                            union,
                            sections_union(right_state, right_flags, left_state, left_flags)
                                .unwrap(),
                            "union must be commutative"
                        );
                    }
                }
            }
        }
        for args in [
            (3, 0, 0, 0),
            (0, 0, 3, 0),
            (0, 16, 0, 0),
            (0, 0, 0, 16),
            (u8::MAX, 0, 0, 0),
        ] {
            assert_eq!(
                sections_union(args.0, args.1, args.2, args.3),
                Err(KernelError::InvalidInput)
            );
        }
    }

    #[test]
    fn background_queue_and_admission_preserve_threshold_boundaries() {
        let policy = mutation_policy(9).unwrap();
        assert_eq!(policy.state_section, 1);
        assert!(policy.continuations);
        assert!(policy.requires_continuation_journal);
        assert!(policy.hot_continuation_state);

        assert_eq!(mutation_reason(9, None), Ok("turn_state:".into()));
        assert_eq!(
            mutation_reason(30, Some("snow-雪")),
            Ok("profile_auth_backoff:snow-雪".into()),
        );
        assert_eq!(
            mutation_reason(u8::MAX, None),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(enqueue_backlog(0).unwrap(), 0);
        assert_eq!(enqueue_backlog(3).unwrap(), 2);
        assert!(queue_pressure_active([8, 0, 0], [8, 8, 16]).unwrap());
        assert_eq!(
            queue_enqueue_plan(2, 18, [8, 8, 16]).unwrap(),
            RuntimeBackgroundQueuePlan {
                backlog: 17,
                pressure_active: true,
            }
        );
        assert_eq!(
            admission_plan(1, 2, 2, 2, true).unwrap(),
            RuntimeAdmissionPlan::Allow {
                next_active: 2,
                next_lane_active: 3,
                bypassed_lane_limit: true,
            }
        );
        assert_eq!(
            admission_plan(2, 2, 0, 2, false).unwrap(),
            RuntimeAdmissionPlan::GlobalLimit {
                active: 2,
                limit: 2,
            }
        );
        assert_eq!(
            profile_inflight_acquire_plan(1, 1, Some(2)).unwrap(),
            RuntimeProfileInflightAcquirePlan {
                accepted: true,
                next: 2,
                weight: 1,
            }
        );
        assert_eq!(
            profile_inflight_release_plan(Some(1), 2).unwrap(),
            RuntimeProfileInflightReleasePlan {
                remaining: 0,
                count_before: 1,
                underflow: true,
                weight: 2,
            }
        );
        assert_eq!(lane_limit(3, [1, 2, 3, 4]).unwrap(), 4);
        assert_eq!(
            runtime_proxy_admission_policy(1, false, true, false).unwrap(),
            RuntimeProxyAdmissionPolicy {
                background_queue_pressure_affects_route: true,
                pressure_mode: true,
                lane_limit_marks_global_overload: false,
                shed_fresh_compact_request: true,
            }
        );
        assert!(
            !runtime_proxy_admission_policy(0, false, true, false)
                .unwrap()
                .pressure_mode
        );
    }

    #[test]
    fn admission_distinguishes_session_ownership_from_fresh_lane_pressure() {
        assert_eq!(
            runtime_proxy_admission_policy(ROUTE_COMPACT, false, true, true),
            Ok(RuntimeProxyAdmissionPolicy {
                background_queue_pressure_affects_route: true,
                pressure_mode: true,
                lane_limit_marks_global_overload: false,
                shed_fresh_compact_request: false,
            }),
        );
        for (route, owned) in [
            (ROUTE_RESPONSES, true),
            (ROUTE_COMPACT, false),
            (ROUTE_WEBSOCKET, true),
            (ROUTE_STANDARD, false),
        ] {
            assert_eq!(
                runtime_proxy_admission_affinity(route, false, true),
                Ok(RuntimeProxyAdmissionAffinity { owned }),
            );
        }
        assert_eq!(
            runtime_proxy_admission_policy(u8::MAX, false, false, false),
            Err(KernelError::InvalidInput),
        );
    }

    #[test]
    fn due_jobs_plan_selects_all_ready_and_shortest_future_wait() {
        assert_eq!(
            due_jobs_plan(&[-1, 0, 5, 2]).unwrap(),
            RuntimeDueJobsPlan {
                due_indices: vec![0, 1],
                wait_nanos: Some(0),
            }
        );
        assert_eq!(
            due_jobs_plan(&[5, 2, 9]).unwrap(),
            RuntimeDueJobsPlan {
                due_indices: Vec::new(),
                wait_nanos: Some(2),
            }
        );
        assert_eq!(
            due_jobs_plan(&[]).unwrap(),
            RuntimeDueJobsPlan {
                due_indices: Vec::new(),
                wait_nanos: None,
            }
        );
        assert_eq!(
            due_jobs_plan(&vec![1; RUNTIME_STATE_DUE_JOBS_MAX + 1]),
            Err(KernelError::InvalidInput),
        );
    }
}
