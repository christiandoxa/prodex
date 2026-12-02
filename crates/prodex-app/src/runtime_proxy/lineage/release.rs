use super::helpers::{
    drain_runtime_response_turn_state_lineage, runtime_live_response_turn_states_for_profile,
};
use super::*;
pub(crate) fn release_runtime_compact_lineage(
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    session_id: Option<&str>,
    turn_state: Option<&str>,
    reason: &str,
) -> Result<bool> {
    let session_id = session_id.map(str::trim).filter(|value| !value.is_empty());
    let turn_state = turn_state.map(str::trim).filter(|value| !value.is_empty());
    if session_id.is_none() && turn_state.is_none() {
        return Ok(false);
    }

    let mut runtime = shared
        .runtime
        .lock()
        .map_err(|_| anyhow::anyhow!("runtime auto-rotate state is poisoned"))?;
    let mut changed = false;
    let now = Local::now().timestamp();

    if let Some(session_id) = session_id {
        let key = runtime_compact_session_lineage_key(session_id);
        if runtime
            .session_id_bindings
            .get(&key)
            .is_some_and(|binding| binding.profile_name == profile_name)
        {
            runtime.session_id_bindings.remove(&key);
            let _ = runtime_mark_continuation_status_dead(
                &mut runtime.continuation_statuses,
                RuntimeContinuationBindingKind::SessionId,
                &key,
                now,
            );
            changed = true;
        }
    }

    if let Some(turn_state) = turn_state {
        let key = runtime_compact_turn_state_lineage_key(turn_state);
        if runtime
            .turn_state_bindings
            .get(&key)
            .is_some_and(|binding| binding.profile_name == profile_name)
        {
            runtime.turn_state_bindings.remove(&key);
            let _ = runtime_mark_continuation_status_dead(
                &mut runtime.continuation_statuses,
                RuntimeContinuationBindingKind::TurnState,
                &key,
                now,
            );
            changed = true;
        }
    }

    if changed {
        schedule_runtime_state_save_from_runtime(
            shared,
            &runtime,
            RuntimeStateMutation::CompactLineageRelease(profile_name.to_string()),
        );
        drop(runtime);
        runtime_proxy_log(
            shared,
            format!(
                "compact_lineage_released profile={profile_name} reason={reason} session={} turn_state={}",
                session_id.unwrap_or("-"),
                turn_state.unwrap_or("-"),
            ),
        );
    } else {
        drop(runtime);
    }
    Ok(changed)
}

pub(crate) fn clear_runtime_dead_response_bindings(
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    response_ids: &[String],
    reason: &str,
) -> Result<bool> {
    let mut response_ids = response_ids
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>();
    if response_ids.is_empty() {
        return Ok(false);
    }
    if response_ids.len() > 1 {
        response_ids.sort_unstable();
        response_ids.dedup();
    }

    let mut runtime = shared
        .runtime
        .lock()
        .map_err(|_| anyhow::anyhow!("runtime auto-rotate state is poisoned"))?;
    let now = Local::now().timestamp();
    let mut changed = false;
    let mut dead_turn_states = BTreeSet::new();
    for response_id in &response_ids {
        let (response_changed, removed_turn_states) =
            clear_runtime_dead_response_binding(&mut runtime, response_id, profile_name, now);
        changed = response_changed || changed;
        dead_turn_states.extend(removed_turn_states);
    }
    let surviving_turn_states = runtime_live_response_turn_states_for_profile(
        &runtime.state.response_profile_bindings,
        profile_name,
        &dead_turn_states,
    );
    changed = clear_runtime_dead_turn_state_bindings(
        &mut runtime,
        profile_name,
        dead_turn_states,
        &surviving_turn_states,
        now,
    ) || changed;

    if changed {
        schedule_runtime_state_save_from_runtime(
            shared,
            &runtime,
            RuntimeStateMutation::DeadResponseBindingClear(profile_name.to_string()),
        );
        drop(runtime);
        runtime_proxy_log(
            shared,
            format!(
                "response_bindings_cleared profile={profile_name} count={} first={:?} reason={reason}",
                response_ids.len(),
                response_ids.first().copied(),
            ),
        );
    } else {
        drop(runtime);
    }

    Ok(changed)
}

fn clear_runtime_dead_response_binding(
    runtime: &mut RuntimeRotationState,
    response_id: &str,
    profile_name: &str,
    now: i64,
) -> (bool, BTreeSet<String>) {
    if runtime
        .state
        .response_profile_bindings
        .get(response_id)
        .is_some_and(|binding| binding.profile_name != profile_name)
    {
        return (false, BTreeSet::new());
    }
    let mut changed = runtime
        .state
        .response_profile_bindings
        .remove(response_id)
        .is_some();
    let removed_turn_states = drain_runtime_response_turn_state_lineage(
        &mut runtime.state.response_profile_bindings,
        response_id,
        Some(profile_name),
    );
    changed = !removed_turn_states.is_empty() || changed;
    changed = runtime_mark_continuation_status_dead(
        &mut runtime.continuation_statuses,
        RuntimeContinuationBindingKind::Response,
        response_id,
        now,
    ) || changed;
    (changed, removed_turn_states)
}

fn clear_runtime_dead_turn_state_bindings(
    runtime: &mut RuntimeRotationState,
    profile_name: &str,
    dead_turn_states: BTreeSet<String>,
    surviving_turn_states: &BTreeSet<String>,
    now: i64,
) -> bool {
    let mut changed = false;
    for turn_state in dead_turn_states {
        let binding_matches = runtime
            .turn_state_bindings
            .get(turn_state.as_str())
            .is_some_and(|binding| binding.profile_name == profile_name);
        let release = prodex_kernel::runtime_lineage::dead_turn_state_release_plan(
            binding_matches,
            surviving_turn_states.contains(turn_state.as_str()),
        )
        .expect("kernel dead turn-state release planner returned invalid output");
        if release {
            changed = runtime
                .turn_state_bindings
                .remove(turn_state.as_str())
                .is_some()
                || changed;
            changed = runtime_mark_continuation_status_dead(
                &mut runtime.continuation_statuses,
                RuntimeContinuationBindingKind::TurnState,
                turn_state.as_str(),
                now,
            ) || changed;
        }
    }
    changed
}
pub(super) fn release_runtime_affinity_bindings(
    runtime: &mut RuntimeRotationState,
    profile_name: &str,
    previous_response_id: Option<&str>,
    turn_state: Option<&str>,
    session_id: Option<&str>,
    now: i64,
) -> bool {
    let previous_response_matches = previous_response_id.is_some_and(|response_id| {
        runtime
            .state
            .response_profile_bindings
            .get(response_id)
            .is_some_and(|binding| binding.profile_name == profile_name)
    });
    let turn_state_matches = turn_state.is_some_and(|turn_state| {
        runtime
            .turn_state_bindings
            .get(turn_state)
            .is_some_and(|binding| binding.profile_name == profile_name)
    });
    let compact_key = session_id.map(runtime_compact_session_lineage_key);
    let session_matches = session_id.is_some_and(|session_id| {
        runtime
            .session_id_bindings
            .get(session_id)
            .is_some_and(|binding| binding.profile_name == profile_name)
    });
    let compact_session_matches = compact_key.as_deref().is_some_and(|key| {
        runtime
            .session_id_bindings
            .get(key)
            .is_some_and(|binding| binding.profile_name == profile_name)
    });
    let plan = prodex_kernel::runtime_lineage::release_plan(
        previous_response_id.is_some(),
        previous_response_matches,
        turn_state.is_some(),
        turn_state_matches,
        session_id.is_some(),
        session_matches,
        compact_session_matches,
    )
    .expect("kernel lineage release planner returned invalid output");

    let mut changed = false;
    if plan.response {
        let response_id =
            previous_response_id.expect("kernel response release requires previous-response id");
        runtime.state.response_profile_bindings.remove(response_id);
        let _ = clear_runtime_response_turn_state_lineage(
            &mut runtime.state.response_profile_bindings,
            response_id,
        );
        let _ = runtime_mark_continuation_status_dead(
            &mut runtime.continuation_statuses,
            RuntimeContinuationBindingKind::Response,
            response_id,
            now,
        );
        changed = true;
    }

    if plan.turn_state {
        let turn_state = turn_state.expect("kernel turn-state release requires turn-state id");
        runtime.turn_state_bindings.remove(turn_state);
        let _ = runtime_mark_continuation_status_dead(
            &mut runtime.continuation_statuses,
            RuntimeContinuationBindingKind::TurnState,
            turn_state,
            now,
        );
        changed = true;
    }

    if plan.session {
        let session_id = session_id.expect("kernel session release requires session id");
        runtime.session_id_bindings.remove(session_id);
        runtime.state.session_profile_bindings.remove(session_id);
        let _ = runtime_mark_continuation_status_dead(
            &mut runtime.continuation_statuses,
            RuntimeContinuationBindingKind::SessionId,
            session_id,
            now,
        );
        changed = true;
    }

    if plan.compact_session {
        let compact_key = compact_key
            .as_deref()
            .expect("kernel compact-session release requires compact lineage key");
        runtime.session_id_bindings.remove(compact_key);
        runtime.state.session_profile_bindings.remove(compact_key);
        let _ = runtime_mark_continuation_status_dead(
            &mut runtime.continuation_statuses,
            RuntimeContinuationBindingKind::SessionId,
            compact_key,
            now,
        );
        changed = true;
    }

    changed
}

pub(crate) fn release_runtime_session_affinity(
    shared: &RuntimeRotationProxyShared,
    session_id: &str,
    reason: &str,
) -> Result<bool> {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        return Ok(false);
    }
    let compact_key = runtime_compact_session_lineage_key(session_id);
    let mut runtime = shared
        .runtime
        .lock()
        .map_err(|_| anyhow::anyhow!("runtime auto-rotate state is poisoned"))?;
    let now = Local::now().timestamp();
    let mut changed = runtime.session_id_bindings.remove(session_id).is_some();
    changed = runtime.session_id_bindings.remove(&compact_key).is_some() || changed;
    changed = runtime
        .state
        .session_profile_bindings
        .remove(session_id)
        .is_some()
        || changed;
    changed = runtime
        .state
        .session_profile_bindings
        .remove(&compact_key)
        .is_some()
        || changed;
    changed = runtime_mark_continuation_status_dead(
        &mut runtime.continuation_statuses,
        RuntimeContinuationBindingKind::SessionId,
        session_id,
        now,
    ) || changed;
    changed = runtime_mark_continuation_status_dead(
        &mut runtime.continuation_statuses,
        RuntimeContinuationBindingKind::SessionId,
        &compact_key,
        now,
    ) || changed;
    if changed {
        schedule_runtime_state_save_from_runtime(
            shared,
            &runtime,
            RuntimeStateMutation::SessionAffinityRelease(reason.to_string()),
        );
        drop(runtime);
        runtime_proxy_log(
            shared,
            format!("session_affinity_released reason={reason} session_id={session_id}"),
        );
    }
    Ok(changed)
}

#[derive(Debug, Clone, Copy)]
enum RuntimeAffinityReleaseReason {
    Quota,
    AuthFailed,
    RetryableFailure(&'static str),
    SessionRotation,
}

impl RuntimeAffinityReleaseReason {
    fn label(self) -> &'static str {
        match self {
            Self::Quota => "quota",
            Self::AuthFailed => "auth_failed",
            Self::RetryableFailure(reason) => reason,
            Self::SessionRotation => "session_rotation",
        }
    }

    fn mutation(self, profile_name: &str) -> RuntimeStateMutation {
        match self {
            Self::Quota => RuntimeStateMutation::QuotaRelease(profile_name.to_string()),
            Self::AuthFailed => RuntimeStateMutation::AuthFailedRelease(profile_name.to_string()),
            Self::RetryableFailure(reason) => {
                RuntimeStateMutation::SessionAffinityRelease(reason.to_string())
            }
            Self::SessionRotation => {
                RuntimeStateMutation::SessionAffinityRelease("selection_rotation".to_string())
            }
        }
    }
}

pub(crate) fn release_runtime_rotated_session_affinity(
    shared: &RuntimeRotationProxyShared,
    previous_profile: Option<&str>,
    selected_profile: Option<&str>,
    session_id: Option<&str>,
) -> Result<bool> {
    let (Some(previous_profile), Some(selected_profile)) = (previous_profile, selected_profile)
    else {
        return Ok(false);
    };
    if previous_profile == selected_profile {
        return Ok(false);
    }
    release_runtime_profile_affinity(
        shared,
        previous_profile,
        None,
        None,
        session_id,
        RuntimeAffinityReleaseReason::SessionRotation,
    )
}

pub(crate) fn release_runtime_quota_blocked_affinity(
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    previous_response_id: Option<&str>,
    turn_state: Option<&str>,
    session_id: Option<&str>,
) -> Result<bool> {
    release_runtime_profile_affinity(
        shared,
        profile_name,
        previous_response_id,
        turn_state,
        session_id,
        RuntimeAffinityReleaseReason::Quota,
    )
}

pub(crate) fn release_runtime_auth_failed_affinity(
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    previous_response_id: Option<&str>,
    turn_state: Option<&str>,
    session_id: Option<&str>,
) -> Result<bool> {
    release_runtime_profile_affinity(
        shared,
        profile_name,
        previous_response_id,
        turn_state,
        session_id,
        RuntimeAffinityReleaseReason::AuthFailed,
    )
}

pub(crate) fn release_runtime_retryable_failure_affinity(
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    previous_response_id: Option<&str>,
    turn_state: Option<&str>,
    session_id: Option<&str>,
    reason: &'static str,
) -> Result<bool> {
    release_runtime_profile_affinity(
        shared,
        profile_name,
        previous_response_id,
        turn_state,
        session_id,
        RuntimeAffinityReleaseReason::RetryableFailure(reason),
    )
}

fn release_runtime_profile_affinity(
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    previous_response_id: Option<&str>,
    turn_state: Option<&str>,
    session_id: Option<&str>,
    reason: RuntimeAffinityReleaseReason,
) -> Result<bool> {
    let mut runtime = shared
        .runtime
        .lock()
        .map_err(|_| anyhow::anyhow!("runtime auto-rotate state is poisoned"))?;
    let now = Local::now().timestamp();
    let changed = release_runtime_affinity_bindings(
        &mut runtime,
        profile_name,
        previous_response_id,
        turn_state,
        session_id,
        now,
    );

    if changed {
        let reason_label = reason.label();
        schedule_runtime_state_save_from_runtime(shared, &runtime, reason.mutation(profile_name));
        drop(runtime);
        runtime_proxy_log(
            shared,
            format!(
                "{reason_label}_release_affinity profile={profile_name} previous_response_id={:?} turn_state={:?} session_id={:?}",
                previous_response_id, turn_state, session_id
            ),
        );
    } else {
        drop(runtime);
    }

    Ok(changed)
}

pub(crate) fn release_runtime_previous_response_affinity(
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    previous_response_id: Option<&str>,
    turn_state: Option<&str>,
    session_id: Option<&str>,
    route_kind: RuntimeRouteKind,
) -> Result<bool> {
    let previous_response_failures = note_runtime_previous_response_not_found(
        shared,
        profile_name,
        previous_response_id,
        route_kind,
    )?;
    if previous_response_failures < RUNTIME_PREVIOUS_RESPONSE_NEGATIVE_CACHE_FAILURE_THRESHOLD {
        runtime_proxy_log(
            shared,
            format!(
                "previous_response_release_deferred profile={profile_name} route={} previous_response_id={:?} failures={previous_response_failures}",
                runtime_route_kind_label(route_kind),
                previous_response_id,
            ),
        );
        return Ok(false);
    }
    let mut runtime = shared
        .runtime
        .lock()
        .map_err(|_| anyhow::anyhow!("runtime auto-rotate state is poisoned"))?;
    let now = Local::now().timestamp();
    let changed = release_runtime_affinity_bindings(
        &mut runtime,
        profile_name,
        previous_response_id,
        turn_state,
        session_id,
        now,
    );

    if changed {
        schedule_runtime_state_save_from_runtime(
            shared,
            &runtime,
            RuntimeStateMutation::PreviousResponseRelease(profile_name.to_string()),
        );
        drop(runtime);
        runtime_proxy_log(
            shared,
            format!(
                "previous_response_release_affinity profile={profile_name} previous_response_id={:?} turn_state={:?} session_id={:?}",
                previous_response_id, turn_state, session_id
            ),
        );
    } else {
        drop(runtime);
    }

    Ok(changed)
}
