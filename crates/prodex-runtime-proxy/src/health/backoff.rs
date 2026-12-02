use std::collections::BTreeMap;

use crate::{RuntimeRouteKind, runtime_route_kind_from_label};

use super::{
    RUNTIME_PROFILE_CIRCUIT_HALF_OPEN_PROBE_MAX_SECONDS,
    RUNTIME_PROFILE_CIRCUIT_HALF_OPEN_PROBE_SECONDS, RUNTIME_PROFILE_CIRCUIT_OPEN_MAX_SECONDS,
    RUNTIME_PROFILE_CIRCUIT_OPEN_SECONDS, RUNTIME_PROFILE_CIRCUIT_OPEN_THRESHOLD,
    RUNTIME_PROFILE_CIRCUIT_REOPEN_MAX_STAGE, RUNTIME_PROFILE_TRANSPORT_BACKOFF_SECONDS,
    RuntimeProfileBackoffs, RuntimeProfileHealthEntry,
    runtime_profile_effective_health_score_from_map, runtime_profile_route_circuit_key,
    runtime_profile_route_health_key, runtime_profile_route_key_parts,
    runtime_profile_transport_backoff_key, runtime_profile_transport_backoff_profile_name,
};

fn kernel_active_profile_backoff(
    deadlines: impl IntoIterator<Item = i64>,
    now: i64,
) -> Option<i64> {
    let deadlines = deadlines.into_iter().collect::<Vec<_>>();
    prodex_kernel::runtime::profile_active_backoff_max(&deadlines, now)
        .expect("kernel active backoff deadline reduction returned invalid output")
}

pub fn runtime_profile_transport_backoff_until_from_map(
    transport_backoff_until: &BTreeMap<String, i64>,
    profile_name: &str,
    route_kind: RuntimeRouteKind,
    now: i64,
) -> Option<i64> {
    let route_key = runtime_profile_transport_backoff_key(profile_name, route_kind);
    kernel_active_profile_backoff(
        [
            transport_backoff_until.get(&route_key).copied(),
            transport_backoff_until.get(profile_name).copied(),
        ]
        .into_iter()
        .flatten(),
        now,
    )
}

pub fn runtime_profile_transport_backoff_max_until(
    transport_backoff_until: &BTreeMap<String, i64>,
    profile_name: &str,
    now: i64,
) -> Option<i64> {
    kernel_active_profile_backoff(
        transport_backoff_until
            .iter()
            .filter(|(key, _)| runtime_profile_transport_backoff_profile_name(key) == profile_name)
            .map(|(_, until)| *until),
        now,
    )
}

pub fn runtime_profile_name_in_retry_backoff(
    profile_name: &str,
    retry_backoff_until: &BTreeMap<String, i64>,
    now: i64,
) -> bool {
    kernel_active_profile_backoff(retry_backoff_until.get(profile_name).copied(), now).is_some()
}

pub fn runtime_profile_name_in_transport_backoff(
    profile_name: &str,
    transport_backoff_until: &BTreeMap<String, i64>,
    route_kind: RuntimeRouteKind,
    now: i64,
) -> bool {
    runtime_profile_transport_backoff_until_from_map(
        transport_backoff_until,
        profile_name,
        route_kind,
        now,
    )
    .is_some()
}

pub fn runtime_profile_name_in_retry_or_transport_backoff(
    profile_name: &str,
    retry_backoff_until: &BTreeMap<String, i64>,
    transport_backoff_until: &BTreeMap<String, i64>,
    route_kind: RuntimeRouteKind,
    now: i64,
) -> bool {
    let route_key = runtime_profile_transport_backoff_key(profile_name, route_kind);
    kernel_active_profile_backoff(
        [
            retry_backoff_until.get(profile_name).copied(),
            transport_backoff_until.get(&route_key).copied(),
            transport_backoff_until.get(profile_name).copied(),
        ]
        .into_iter()
        .flatten(),
        now,
    )
    .is_some()
}

pub fn runtime_profile_name_in_selection_backoff(
    profile_name: &str,
    retry_backoff_until: &BTreeMap<String, i64>,
    transport_backoff_until: &BTreeMap<String, i64>,
    route_circuit_open_until: &BTreeMap<String, i64>,
    route_kind: RuntimeRouteKind,
    now: i64,
) -> bool {
    let route_key = runtime_profile_transport_backoff_key(profile_name, route_kind);
    let circuit_key = runtime_profile_route_circuit_key(profile_name, route_kind);
    kernel_active_profile_backoff(
        [
            retry_backoff_until.get(profile_name).copied(),
            transport_backoff_until.get(&route_key).copied(),
            transport_backoff_until.get(profile_name).copied(),
            route_circuit_open_until.get(&circuit_key).copied(),
        ]
        .into_iter()
        .flatten(),
        now,
    )
    .is_some()
}

pub fn runtime_profile_backoff_sort_key(
    profile_name: &str,
    retry_backoff_until: &BTreeMap<String, i64>,
    transport_backoff_until: &BTreeMap<String, i64>,
    route_circuit_open_until: &BTreeMap<String, i64>,
    route_kind: RuntimeRouteKind,
    now: i64,
) -> (usize, i64, i64, i64) {
    let retry_until = retry_backoff_until.get(profile_name).copied();
    let transport_until = runtime_profile_transport_backoff_until_from_map(
        transport_backoff_until,
        profile_name,
        route_kind,
        now,
    );
    let circuit_until = route_circuit_open_until
        .get(&runtime_profile_route_circuit_key(profile_name, route_kind))
        .copied();
    prodex_kernel::runtime::profile_backoff_sort_key(
        circuit_until,
        transport_until,
        retry_until,
        now,
    )
    .unwrap_or_else(|error| panic!("kernel profile backoff sort key failed: {error:?}"))
}

pub fn runtime_soften_persisted_backoff_map_for_startup(
    backoffs: &mut BTreeMap<String, i64>,
    now: i64,
    max_future_seconds: i64,
) -> bool {
    let mut changed = false;
    backoffs.retain(|_, until| {
        let softened =
            prodex_kernel::runtime::profile_soften_backoff_until(*until, now, max_future_seconds)
                .unwrap_or_else(|error| {
                    panic!("kernel profile backoff softening failed: {error:?}")
                });
        changed |= softened.changed;
        *until = softened.until;
        softened.keep
    });
    changed
}

pub fn runtime_profile_circuit_half_open_probe_seconds(score: u32) -> i64 {
    prodex_kernel::runtime::profile_circuit_half_open_seconds(
        score,
        RUNTIME_PROFILE_CIRCUIT_OPEN_THRESHOLD,
        RUNTIME_PROFILE_CIRCUIT_HALF_OPEN_PROBE_SECONDS,
        RUNTIME_PROFILE_CIRCUIT_HALF_OPEN_PROBE_MAX_SECONDS,
    )
    .unwrap_or_else(|error| panic!("kernel half-open circuit timing failed: {error:?}"))
}

pub fn runtime_profile_circuit_open_seconds(score: u32, reopen_stage: u32) -> i64 {
    prodex_kernel::runtime::profile_circuit_open_seconds(
        score,
        reopen_stage,
        RUNTIME_PROFILE_CIRCUIT_OPEN_THRESHOLD,
        RUNTIME_PROFILE_CIRCUIT_REOPEN_MAX_STAGE,
        RUNTIME_PROFILE_CIRCUIT_OPEN_SECONDS,
        RUNTIME_PROFILE_CIRCUIT_OPEN_MAX_SECONDS,
    )
    .unwrap_or_else(|error| panic!("kernel circuit-open timing failed: {error:?}"))
}

pub fn runtime_profile_route_circuit_probe_seconds<T: RuntimeProfileHealthEntry>(
    profile_scores: &BTreeMap<String, T>,
    route_profile_key: &str,
    now: i64,
) -> i64 {
    let Some((route_label, profile_name)) =
        runtime_profile_route_key_parts(route_profile_key, "__route_circuit__:")
    else {
        return RUNTIME_PROFILE_CIRCUIT_HALF_OPEN_PROBE_SECONDS;
    };
    let Some(route_kind) = runtime_route_kind_from_label(route_label) else {
        return RUNTIME_PROFILE_CIRCUIT_HALF_OPEN_PROBE_SECONDS;
    };
    let score = runtime_profile_effective_health_score_from_map(
        profile_scores,
        &runtime_profile_route_health_key(profile_name, route_kind),
        now,
    );
    runtime_profile_circuit_half_open_probe_seconds(score)
}

pub fn runtime_soften_persisted_route_circuits_for_startup<T: RuntimeProfileHealthEntry>(
    route_circuit_open_until: &mut BTreeMap<String, i64>,
    profile_scores: &BTreeMap<String, T>,
    now: i64,
) -> bool {
    let mut changed = false;
    route_circuit_open_until.retain(|route_profile_key, until| {
        // Rust resolves route/profile health observations; the existing
        // the shared policy softening policy exclusively decides expiry,
        // future clipping, retention and whether the value changed.
        let softened = prodex_kernel::runtime::profile_soften_backoff_until(
            *until,
            now,
            runtime_profile_route_circuit_probe_seconds(profile_scores, route_profile_key, now),
        )
        .expect("kernel persisted route circuit softening returned invalid output");
        changed |= softened.changed;
        *until = softened.until;
        softened.keep
    });
    changed
}

pub fn runtime_soften_persisted_backoffs_for_startup<T: RuntimeProfileHealthEntry>(
    backoffs: &mut RuntimeProfileBackoffs,
    profile_scores: &BTreeMap<String, T>,
    now: i64,
) -> bool {
    let mut changed = runtime_soften_persisted_backoff_map_for_startup(
        &mut backoffs.transport_backoff_until,
        now,
        RUNTIME_PROFILE_TRANSPORT_BACKOFF_SECONDS,
    );
    changed = runtime_soften_persisted_route_circuits_for_startup(
        &mut backoffs.route_circuit_open_until,
        profile_scores,
        now,
    ) || changed;
    changed
}
