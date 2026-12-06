use super::{
    RuntimeProfileSelectionCatalog, RuntimeRotationState, RuntimeRouteKind,
    RuntimeRouteSelectionCatalog, RuntimeRouteSelectionCatalogView, RuntimeRouteSelectionEntry,
    RuntimeSelectionProfileEntry, runtime_profile_auth_failure_active_from_map,
    runtime_profile_backoff_sort_key, runtime_profile_cached_auth_for_selection,
    runtime_profile_health_sort_keys, runtime_profile_inflight_sort_key,
    runtime_profile_name_in_selection_backoff, runtime_profile_usage_cache_is_fresh,
    runtime_usage_snapshot_is_usable,
};

pub(crate) fn runtime_profile_selection_catalog(
    runtime: &RuntimeRotationState,
) -> RuntimeProfileSelectionCatalog {
    RuntimeProfileSelectionCatalog {
        entries: runtime
            .state
            .profiles
            .iter()
            .map(|(name, profile)| RuntimeSelectionProfileEntry {
                name: name.clone(),
                codex_home: profile.codex_home.clone(),
                provider: profile.provider.clone(),
                last_run_selected_at: runtime.state.last_run_selected_at.get(name).copied(),
            })
            .collect(),
    }
}

pub(crate) fn runtime_route_selection_view(
    catalog: &RuntimeRouteSelectionCatalog,
) -> RuntimeRouteSelectionCatalogView<'_> {
    RuntimeRouteSelectionCatalogView {
        entries: &catalog.entries,
    }
}

pub(crate) fn runtime_route_selection_catalog(
    runtime: &RuntimeRotationState,
    profile_inflight: &std::collections::BTreeMap<String, usize>,
    route_kind: RuntimeRouteKind,
    now: i64,
) -> RuntimeRouteSelectionCatalog {
    let has_auth_failure_health = runtime
        .profile_health
        .keys()
        .any(|key| key.starts_with("__auth_failure__:"));
    let profiles = runtime_profile_selection_catalog(runtime).entries;
    let profile_names = profiles
        .iter()
        .map(|profile| profile.name.as_str())
        .collect::<Vec<_>>();
    let health_sort_keys =
        runtime_profile_health_sort_keys(&profile_names, &runtime.profile_health, now, route_kind);
    assert_eq!(
        profiles.len(),
        health_sort_keys.len(),
        "profile health batch must preserve profile order"
    );
    RuntimeRouteSelectionCatalog {
        current_profile: runtime.current_profile.clone(),
        include_code_review: runtime.include_code_review,
        upstream_base_url: runtime.upstream_base_url.clone(),
        entries: profiles
            .into_iter()
            .zip(health_sort_keys)
            .map(|(profile, health_sort_key)| RuntimeRouteSelectionEntry {
                cached_auth_summary: runtime_profile_cached_auth_for_selection(
                    &profile.name,
                    &runtime.profile_usage_auth,
                    &runtime.profile_probe_cache,
                )
                .map(|auth| crate::AuthSummary {
                    label: auth.label.to_owned(),
                    quota_compatible: auth.quota_compatible,
                }),
                cached_probe_entry: runtime
                    .profile_probe_cache
                    .get(&profile.name)
                    .filter(|entry| runtime_profile_usage_cache_is_fresh(entry, now))
                    .cloned(),
                cached_usage_snapshot: runtime
                    .profile_usage_snapshots
                    .get(&profile.name)
                    .filter(|snapshot| runtime_usage_snapshot_is_usable(snapshot, now))
                    .cloned(),
                auth_failure_active: has_auth_failure_health
                    && runtime_profile_auth_failure_active_from_map(
                        &runtime.profile_health,
                        &profile.name,
                        now,
                    ),
                in_selection_backoff: runtime_profile_name_in_selection_backoff(
                    &profile.name,
                    &runtime.profile_retry_backoff_until,
                    &runtime.profile_transport_backoff_until,
                    &runtime.profile_route_circuit_open_until,
                    route_kind,
                    now,
                ),
                backoff_sort_key: runtime_profile_backoff_sort_key(
                    &profile.name,
                    &runtime.profile_retry_backoff_until,
                    &runtime.profile_transport_backoff_until,
                    &runtime.profile_route_circuit_open_until,
                    route_kind,
                    now,
                ),
                inflight_count: runtime_profile_inflight_sort_key(&profile.name, profile_inflight),
                health_sort_key,
                profile,
            })
            .collect(),
    }
}
