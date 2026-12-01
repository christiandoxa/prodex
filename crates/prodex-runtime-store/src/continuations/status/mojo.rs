use super::*;
use prodex_mojo_core::runtime::{
    CONTINUATION_DEAD_PLAN, CONTINUATION_RECENTLY_SUSPECT, CONTINUATION_SHOULD_PERSIST_TOUCH,
    CONTINUATION_SHOULD_REFRESH_VERIFIED, CONTINUATION_SUSPECT_PLAN, CONTINUATION_TOUCH_PLAN,
    CONTINUATION_VERIFY_PLAN, continuation_status_transition,
};

const WIDTH: usize = 12;

fn state_from_tag(tag: i64) -> RuntimeContinuationBindingLifecycle {
    match tag {
        0 => RuntimeContinuationBindingLifecycle::Warm,
        1 => RuntimeContinuationBindingLifecycle::Verified,
        2 => RuntimeContinuationBindingLifecycle::Suspect,
        3 => RuntimeContinuationBindingLifecycle::Dead,
        _ => panic!("invalid Mojo continuation lifecycle"),
    }
}

fn fields(status: &RuntimeContinuationBindingStatus) -> [i64; WIDTH] {
    [
        status.state as i64,
        i64::from(status.confidence),
        i64::from(status.last_touched_at.is_some()),
        status.last_touched_at.unwrap_or(0),
        i64::from(status.last_verified_at.is_some()),
        status.last_verified_at.unwrap_or(0),
        i64::from(status.last_verified_route.is_some()),
        i64::from(status.last_not_found_at.is_some()),
        status.last_not_found_at.unwrap_or(0),
        i64::from(status.not_found_streak),
        i64::from(status.success_count),
        i64::from(status.failure_count),
    ]
}

fn call<const N: usize>(
    op: i64,
    status: &RuntimeContinuationBindingStatus,
    extra: &[i64],
) -> [i64; N] {
    let mut input = [0_i64; 32];
    input[..WIDTH].copy_from_slice(&fields(status));
    input[WIDTH..WIDTH + extra.len()].copy_from_slice(extra);
    continuation_status_transition(op, &input[..WIDTH + extra.len()])
        .expect("Mojo continuation policy rejected valid Rust state")
}

fn boolean(value: i64) -> bool {
    assert!(matches!(value, 0 | 1), "invalid Mojo continuation boolean");
    value == 1
}

fn optional_time(flag: i64, value: i64) -> Option<i64> {
    assert!(matches!(flag, 0 | 1), "invalid Mojo continuation timestamp");
    (flag == 1).then_some(value)
}

fn apply(
    status: &mut RuntimeContinuationBindingStatus,
    op: i64,
    extra: &[i64],
    route: Option<Option<&str>>,
) -> bool {
    let previous = status.clone();
    let out = call::<12>(op, &previous, extra);
    status.state = state_from_tag(out[0]);
    status.confidence = u32::try_from(out[1]).expect("continuation confidence");
    status.last_touched_at = optional_time(out[2], out[3]);
    status.last_verified_at = optional_time(out[4], out[5]);
    status.last_verified_route = match out[6] {
        0 => None,
        1 => route
            .unwrap_or(previous.last_verified_route.as_deref())
            .map(str::to_owned),
        _ => panic!("invalid Mojo continuation route"),
    };
    status.last_not_found_at = optional_time(out[7], out[8]);
    status.not_found_streak = u32::try_from(out[9]).expect("continuation streak");
    status.success_count = u32::try_from(out[10]).expect("continuation successes");
    status.failure_count = u32::try_from(out[11]).expect("continuation failures");
    *status != previous
}

fn entry<'a>(
    statuses: &'a mut RuntimeContinuationStatuses,
    kind: RuntimeContinuationBindingKind,
    key: &str,
) -> &'a mut RuntimeContinuationBindingStatus {
    super::runtime_continuation_status_map_mut(statuses, kind)
        .entry(key.to_owned())
        .or_default()
}

macro_rules! optional_status_bool {
    ($name:ident, $op:ident, $($field:ident),+ $(,)?) => {
        pub fn $name(
            status: Option<&RuntimeContinuationBindingStatus>,
            now: i64,
            policy: RuntimeContinuationStatusPolicy,
        ) -> bool {
            let present = status.is_some();
            let default = RuntimeContinuationBindingStatus::default();
            boolean(call::<1>(
                $op,
                status.unwrap_or(&default),
                &[i64::from(present), now, $(i64::from(policy.$field)),+],
            )[0])
        }
    };
}

optional_status_bool!(
    runtime_continuation_status_should_persist_touch,
    CONTINUATION_SHOULD_PERSIST_TOUCH,
    suspect_grace_seconds,
    touch_persist_interval_seconds,
);
optional_status_bool!(
    runtime_continuation_status_recently_suspect,
    CONTINUATION_RECENTLY_SUSPECT,
    suspect_grace_seconds,
    suspect_not_found_streak_limit,
);

pub fn runtime_continuation_status_should_refresh_verified(
    status: Option<&RuntimeContinuationBindingStatus>,
    now: i64,
    route: Option<&str>,
    policy: RuntimeContinuationStatusPolicy,
) -> bool {
    let present = status.is_some();
    let default = RuntimeContinuationBindingStatus::default();
    let status = status.unwrap_or(&default);
    boolean(
        call::<1>(
            CONTINUATION_SHOULD_REFRESH_VERIFIED,
            status,
            &[
                i64::from(present),
                now,
                policy.touch_persist_interval_seconds,
                i64::from(status.last_verified_route.as_deref() == route),
            ],
        )[0],
    )
}

pub fn runtime_mark_continuation_status_verified(
    statuses: &mut RuntimeContinuationStatuses,
    kind: RuntimeContinuationBindingKind,
    key: &str,
    now: i64,
    route: Option<&str>,
    policy: RuntimeContinuationStatusPolicy,
) -> bool {
    apply(
        entry(statuses, kind, key),
        CONTINUATION_VERIFY_PLAN,
        &[
            now,
            i64::from(policy.confidence_max),
            i64::from(policy.verified_confidence_bonus),
            i64::from(route.is_some()),
        ],
        Some(route),
    )
}

macro_rules! mark_status {
    ($name:ident, $op:ident, $($field:ident),+ $(,)?) => {
        pub fn $name(
            statuses: &mut RuntimeContinuationStatuses,
            kind: RuntimeContinuationBindingKind,
            key: &str,
            now: i64,
            policy: RuntimeContinuationStatusPolicy,
        ) -> bool {
            apply(
                entry(statuses, kind, key),
                $op,
                &[now, $(i64::from(policy.$field)),+],
                None,
            )
        }
    };
}
mark_status!(
    runtime_mark_continuation_status_touched,
    CONTINUATION_TOUCH_PLAN,
    suspect_grace_seconds,
    confidence_max,
    touch_confidence_bonus,
);
mark_status!(
    runtime_mark_continuation_status_suspect,
    CONTINUATION_SUSPECT_PLAN,
    suspect_not_found_streak_limit,
    suspect_confidence_penalty,
);
pub fn runtime_mark_continuation_status_dead(
    statuses: &mut RuntimeContinuationStatuses,
    kind: RuntimeContinuationBindingKind,
    key: &str,
    now: i64,
    policy: RuntimeContinuationStatusPolicy,
) -> bool {
    let mut changed = apply(
        entry(statuses, kind, key),
        CONTINUATION_DEAD_PLAN,
        &[now, i64::from(policy.suspect_not_found_streak_limit)],
        None,
    );
    if kind == RuntimeContinuationBindingKind::SessionId {
        let event_at = statuses
            .session_id
            .get(key)
            .and_then(|status| status.last_not_found_at);
        let previous = statuses.session_release_epochs.get(key).copied();
        let epoch =
            prodex_mojo_core::runtime_lineage::merge_session_release_epoch(previous, event_at)
                .expect("Mojo session release epoch merge failed");
        if let Some(epoch) = epoch {
            changed |= previous != Some(epoch);
            statuses
                .session_release_epochs
                .insert(key.to_owned(), epoch);
        }
    }
    changed
}
