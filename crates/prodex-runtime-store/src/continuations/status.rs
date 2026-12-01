use super::*;

mod mojo;

pub use mojo::{
    runtime_continuation_status_recently_suspect, runtime_continuation_status_should_persist_touch,
    runtime_continuation_status_should_refresh_verified, runtime_mark_continuation_status_dead,
    runtime_mark_continuation_status_suspect, runtime_mark_continuation_status_touched,
    runtime_mark_continuation_status_verified,
};

pub fn runtime_binding_touch_should_persist(bound_at: i64, now: i64, interval: i64) -> bool {
    now.saturating_sub(bound_at) > interval
}

fn last_event(status: &RuntimeContinuationBindingStatus) -> Option<i64> {
    status
        .last_touched_at
        .max(status.last_verified_at)
        .max(status.last_not_found_at)
}

fn is_terminal(status: &RuntimeContinuationBindingStatus, suspect_limit: u32) -> bool {
    use RuntimeContinuationBindingLifecycle::{Dead, Suspect};

    status.state == Dead
        || status.not_found_streak >= suspect_limit
        || (status.state == Suspect && status.confidence == 0 && status.failure_count > 0)
}

pub fn runtime_continuation_status_is_terminal(
    status: &RuntimeContinuationBindingStatus,
    policy: RuntimeContinuationCompactionPolicy,
) -> bool {
    is_terminal(status, policy.suspect_not_found_streak_limit)
}

pub fn runtime_continuation_status_is_stale_verified(
    status: &RuntimeContinuationBindingStatus,
    now: i64,
    policy: RuntimeContinuationCompactionPolicy,
) -> bool {
    status.state == RuntimeContinuationBindingLifecycle::Verified
        && last_event(status)
            .is_some_and(|last| now.saturating_sub(last) >= policy.verified_stale_seconds)
}

pub fn runtime_continuation_status_should_retain_with_binding(
    status: &RuntimeContinuationBindingStatus,
    now: i64,
    policy: RuntimeContinuationCompactionPolicy,
) -> bool {
    use RuntimeContinuationBindingLifecycle::*;

    match status.state {
        Dead => false,
        Warm | Verified => {
            status.confidence > 0
                || status.success_count > 0
                || status.last_verified_at.is_some()
                || status.last_touched_at.is_some()
        }
        Suspect => {
            status.not_found_streak < policy.suspect_not_found_streak_limit
                && status.confidence > 0
                && status.last_not_found_at.is_some_and(|event_at| {
                    now.saturating_sub(event_at) < policy.suspect_grace_seconds
                })
        }
    }
}

pub fn runtime_continuation_status_should_retain_without_binding(
    status: &RuntimeContinuationBindingStatus,
    now: i64,
    policy: RuntimeContinuationCompactionPolicy,
) -> bool {
    if status.state == RuntimeContinuationBindingLifecycle::Dead {
        status
            .last_not_found_at
            .or(status.last_touched_at)
            .is_some_and(|event_at| now.saturating_sub(event_at) < policy.dead_grace_seconds)
    } else {
        runtime_continuation_status_should_retain_with_binding(status, now, policy)
    }
}

pub fn runtime_continuation_dead_status_shadowed_by_binding(
    binding: &ResponseProfileBinding,
    status: &RuntimeContinuationBindingStatus,
) -> bool {
    status.state == RuntimeContinuationBindingLifecycle::Dead
        && status
            .last_not_found_at
            .or(status.last_touched_at)
            .is_some_and(|event_at| binding.bound_at > event_at)
}

pub fn runtime_continuation_binding_should_retain(
    binding: &ResponseProfileBinding,
    status: Option<&RuntimeContinuationBindingStatus>,
    now: i64,
    policy: RuntimeContinuationCompactionPolicy,
) -> bool {
    if is_hard_binding_conflict_profile(&binding.profile_name) {
        return true;
    }
    let Some(status) = status else {
        return binding.bound_at <= now;
    };
    runtime_continuation_dead_status_shadowed_by_binding(binding, status)
        || (!runtime_continuation_status_is_terminal(status, policy)
            && runtime_continuation_status_should_retain_with_binding(status, now, policy))
}

type StatusEvidence = (u8, u32, u32, u32, u8, i64, i64, i64);

fn evidence(status: &RuntimeContinuationBindingStatus, confidence_max: u32) -> StatusEvidence {
    use RuntimeContinuationBindingLifecycle::*;

    let rank = match status.state {
        Dead => 0,
        Suspect => 1,
        Warm => 2,
        Verified => 3,
    };
    (
        rank,
        status.confidence.min(confidence_max),
        status.success_count,
        u32::MAX - status.not_found_streak,
        u8::from(status.last_verified_route.is_some()),
        status.last_verified_at.unwrap_or(i64::MIN),
        status.last_touched_at.unwrap_or(i64::MIN),
        status.last_not_found_at.unwrap_or(i64::MIN),
    )
}

pub fn runtime_continuation_status_should_replace(
    candidate: &RuntimeContinuationBindingStatus,
    current: &RuntimeContinuationBindingStatus,
    policy: RuntimeContinuationCompactionPolicy,
) -> bool {
    let candidate_event = last_event(candidate);
    let current_event = last_event(current);
    if candidate_event != current_event {
        return candidate_event > current_event;
    }
    let candidate_terminal = runtime_continuation_status_is_terminal(candidate, policy);
    let current_terminal = runtime_continuation_status_is_terminal(current, policy);
    if candidate_terminal != current_terminal {
        return candidate_terminal;
    }
    evidence(candidate, policy.confidence_max) > evidence(current, policy.confidence_max)
}

pub fn runtime_continuation_binding_retention_sort_key(
    binding: &ResponseProfileBinding,
    status: Option<&RuntimeContinuationBindingStatus>,
    policy: RuntimeContinuationCompactionPolicy,
) -> (u8, u32, u32, u32, u8, i64, i64, i64, i64) {
    let (rank, confidence, successes, streak, route, verified, touched, not_found) =
        if is_hard_binding_conflict_profile(&binding.profile_name) {
            (
                u8::MAX,
                u32::MAX,
                u32::MAX,
                u32::MAX,
                u8::MAX,
                i64::MAX,
                i64::MAX,
                i64::MAX,
            )
        } else {
            status.map_or((0, 0, 0, 0, 0, i64::MIN, i64::MIN, i64::MIN), |status| {
                evidence(status, policy.confidence_max)
            })
        };
    (
        rank,
        confidence,
        successes,
        streak,
        route,
        verified,
        touched,
        not_found,
        binding.bound_at,
    )
}

pub fn runtime_continuation_status_retention_sort_key(
    key: &str,
    status: &RuntimeContinuationBindingStatus,
    bindings: &BTreeMap<String, ResponseProfileBinding>,
    policy: RuntimeContinuationCompactionPolicy,
) -> (u8, u8, u32, u32, u32, u8, i64, i64, i64, i64) {
    let (rank, confidence, successes, streak, route, verified, touched, not_found) =
        evidence(status, policy.confidence_max);
    let binding = bindings.get(key);
    (
        u8::from(binding.is_some()),
        rank,
        confidence,
        successes,
        streak,
        route,
        verified,
        touched,
        not_found,
        binding.map_or(i64::MIN, |binding| binding.bound_at),
    )
}

pub fn runtime_continuation_status_map(
    statuses: &RuntimeContinuationStatuses,
    kind: RuntimeContinuationBindingKind,
) -> &BTreeMap<String, RuntimeContinuationBindingStatus> {
    match kind {
        RuntimeContinuationBindingKind::Response => &statuses.response,
        RuntimeContinuationBindingKind::TurnState => &statuses.turn_state,
        RuntimeContinuationBindingKind::SessionId => &statuses.session_id,
    }
}

pub fn runtime_continuation_status_map_mut(
    statuses: &mut RuntimeContinuationStatuses,
    kind: RuntimeContinuationBindingKind,
) -> &mut BTreeMap<String, RuntimeContinuationBindingStatus> {
    match kind {
        RuntimeContinuationBindingKind::Response => &mut statuses.response,
        RuntimeContinuationBindingKind::TurnState => &mut statuses.turn_state,
        RuntimeContinuationBindingKind::SessionId => &mut statuses.session_id,
    }
}

pub fn runtime_continuation_status_label(
    status: &RuntimeContinuationBindingStatus,
) -> &'static str {
    match status.state {
        RuntimeContinuationBindingLifecycle::Warm => "warm",
        RuntimeContinuationBindingLifecycle::Verified => "verified",
        RuntimeContinuationBindingLifecycle::Suspect => "suspect",
        RuntimeContinuationBindingLifecycle::Dead => "dead",
    }
}

pub fn runtime_age_stale_verified_continuation_status(
    statuses: &mut RuntimeContinuationStatuses,
    kind: RuntimeContinuationBindingKind,
    key: &str,
    now: i64,
    policy: RuntimeContinuationCompactionPolicy,
) -> bool {
    let Some(status) = runtime_continuation_status_map_mut(statuses, kind).get_mut(key) else {
        return false;
    };
    if !runtime_continuation_status_is_stale_verified(status, now, policy) {
        return false;
    }
    status.state = RuntimeContinuationBindingLifecycle::Warm;
    true
}

pub fn merge_runtime_continuation_status_map(
    existing: &BTreeMap<String, RuntimeContinuationBindingStatus>,
    incoming: &BTreeMap<String, RuntimeContinuationBindingStatus>,
    live_bindings: &BTreeMap<String, ResponseProfileBinding>,
    now: i64,
    policy: RuntimeContinuationCompactionPolicy,
) -> BTreeMap<String, RuntimeContinuationBindingStatus> {
    let mut merged = existing.clone();
    for (key, status) in incoming {
        let should_replace = merged.get(key).is_none_or(|current| {
            runtime_continuation_status_should_replace(status, current, policy)
        });
        if should_replace {
            merged.insert(key.clone(), status.clone());
        }
    }
    merged.retain(|key, status| {
        live_bindings.contains_key(key)
            || runtime_continuation_status_should_retain_without_binding(status, now, policy)
    });
    merged
}

pub fn merge_runtime_continuation_statuses(
    existing: &RuntimeContinuationStatuses,
    incoming: &RuntimeContinuationStatuses,
    response_bindings: &BTreeMap<String, ResponseProfileBinding>,
    turn_state_bindings: &BTreeMap<String, ResponseProfileBinding>,
    session_id_bindings: &BTreeMap<String, ResponseProfileBinding>,
    now: i64,
    policy: RuntimeContinuationCompactionPolicy,
) -> RuntimeContinuationStatuses {
    RuntimeContinuationStatuses {
        session_release_epochs: super::session_epoch::merge_session_release_epochs(
            existing, incoming,
        ),
        response: merge_runtime_continuation_status_map(
            &existing.response,
            &incoming.response,
            response_bindings,
            now,
            policy,
        ),
        turn_state: merge_runtime_continuation_status_map(
            &existing.turn_state,
            &incoming.turn_state,
            turn_state_bindings,
            now,
            policy,
        ),
        session_id: merge_runtime_continuation_status_map(
            &existing.session_id,
            &incoming.session_id,
            session_id_bindings,
            now,
            policy,
        ),
    }
}

pub fn compact_runtime_continuation_statuses(
    statuses: RuntimeContinuationStatuses,
    continuations: &RuntimeContinuationStore<ResponseProfileBinding>,
    now: i64,
    policy: RuntimeContinuationCompactionPolicy,
) -> RuntimeContinuationStatuses {
    let mut merged = merge_runtime_continuation_statuses(
        &RuntimeContinuationStatuses::default(),
        &statuses,
        &continuations.response_profile_bindings,
        &continuations.turn_state_bindings,
        &continuations.session_id_bindings,
        now,
        policy,
    );
    merged.response.retain(|key, status| {
        if let Some(binding) = continuations.response_profile_bindings.get(key) {
            !runtime_continuation_dead_status_shadowed_by_binding(binding, status)
                && runtime_continuation_status_should_retain_with_binding(status, now, policy)
        } else {
            runtime_continuation_status_should_retain_without_binding(status, now, policy)
        }
    });
    merged.turn_state.retain(|key, status| {
        if let Some(binding) = continuations.turn_state_bindings.get(key) {
            !runtime_continuation_dead_status_shadowed_by_binding(binding, status)
                && runtime_continuation_status_should_retain_with_binding(status, now, policy)
        } else {
            runtime_continuation_status_should_retain_without_binding(status, now, policy)
        }
    });
    merged.session_id.retain(|key, status| {
        if let Some(binding) = continuations.session_id_bindings.get(key) {
            !runtime_continuation_dead_status_shadowed_by_binding(binding, status)
                && runtime_continuation_status_should_retain_with_binding(status, now, policy)
        } else {
            runtime_continuation_status_should_retain_without_binding(status, now, policy)
        }
    });
    prune_runtime_continuation_status_map(
        &mut merged.response,
        &continuations.response_profile_bindings,
        policy.response_status_limit,
        policy,
    );
    prune_runtime_continuation_status_map(
        &mut merged.turn_state,
        &continuations.turn_state_bindings,
        policy.turn_state_status_limit,
        policy,
    );
    prune_runtime_continuation_status_map(
        &mut merged.session_id,
        &continuations.session_id_bindings,
        policy.session_id_status_limit,
        policy,
    );
    merged
}
