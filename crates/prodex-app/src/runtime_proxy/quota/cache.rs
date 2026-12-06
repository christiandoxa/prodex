use super::*;

pub(crate) fn runtime_profile_usage_cache_is_fresh(
    entry: &RuntimeProfileProbeCacheEntry,
    now: i64,
) -> bool {
    prodex_runtime_quota::runtime_profile_usage_cache_is_fresh(
        entry,
        now,
        RUNTIME_PROFILE_USAGE_CACHE_FRESH_SECONDS,
    )
}

pub(crate) fn runtime_profile_probe_cache_freshness(
    entry: &RuntimeProfileProbeCacheEntry,
    now: i64,
) -> RuntimeProbeCacheFreshness {
    prodex_runtime_quota::runtime_profile_probe_cache_freshness(
        entry,
        now,
        RUNTIME_PROFILE_USAGE_CACHE_FRESH_SECONDS,
        RUNTIME_PROFILE_USAGE_CACHE_STALE_GRACE_SECONDS,
    )
}

pub(crate) fn update_runtime_profile_probe_cache_with_usage(
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    usage: UsageResponse,
) -> Result<()> {
    let auth = shared
        .runtime
        .lock()
        .map_err(|_| anyhow::anyhow!("runtime auto-rotate state is poisoned"))?
        .state
        .profiles
        .get(profile_name)
        .map(|profile| profile.provider.auth_summary(&profile.codex_home))
        .unwrap_or(AuthSummary {
            label: "chatgpt".to_string(),
            quota_compatible: true,
        });
    apply_runtime_profile_probe_result(shared, profile_name, auth, Ok(usage))
}

pub(crate) fn runtime_usage_snapshot_is_usable(
    snapshot: &RuntimeProfileUsageSnapshot,
    now: i64,
) -> bool {
    prodex_runtime_quota::runtime_usage_snapshot_is_usable(
        snapshot,
        now,
        RUNTIME_PROFILE_USAGE_CACHE_STALE_GRACE_SECONDS,
    )
}

pub(crate) fn runtime_profile_codex_home(
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
) -> Result<Option<PathBuf>> {
    let runtime = shared
        .runtime
        .lock()
        .map_err(|_| anyhow::anyhow!("runtime auto-rotate state is poisoned"))?;
    Ok(runtime
        .state
        .profiles
        .get(profile_name)
        .map(|profile| profile.codex_home.clone()))
}

#[derive(Clone, Copy)]
pub(crate) struct RuntimeCachedSelectionAuth<'a> {
    pub(crate) label: &'a str,
    pub(crate) quota_compatible: bool,
}

pub(crate) fn runtime_profile_cached_auth_for_selection<'a>(
    profile_name: &str,
    profile_usage_auth: &BTreeMap<String, RuntimeProfileUsageAuthCacheEntry>,
    profile_probe_cache: &'a BTreeMap<String, RuntimeProfileProbeCacheEntry>,
) -> Option<RuntimeCachedSelectionAuth<'a>> {
    if profile_usage_auth.contains_key(profile_name) {
        return Some(RuntimeCachedSelectionAuth {
            label: "chatgpt",
            quota_compatible: true,
        });
    }
    profile_probe_cache
        .get(profile_name)
        .map(|entry| RuntimeCachedSelectionAuth {
            label: &entry.auth.label,
            quota_compatible: entry.auth.quota_compatible,
        })
}

pub(crate) fn runtime_snapshot_blocks_same_request_cold_start_probe(
    snapshot: &RuntimeProfileUsageSnapshot,
    route_kind: RuntimeRouteKind,
    now: i64,
) -> bool {
    prodex_runtime_quota::runtime_snapshot_blocks_same_request_cold_start_probe(
        snapshot,
        route_kind,
        now,
        RUNTIME_PROFILE_USAGE_CACHE_STALE_GRACE_SECONDS,
        runtime_proxy_responses_quota_critical_floor_percent(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_selection_auth_prefers_usage_auth_and_borrows_probe_labels() {
        let usage_auth = RuntimeProfileUsageAuthCacheEntry {
            auth: crate::UsageAuth {
                access_token: "fixture-token".into(),
                account_id: None,
                refresh_token: None,
                expires_at: None,
                last_refresh: None,
            },
            checked_at: 0,
            generation: 0,
        };
        let probe = RuntimeProfileProbeCacheEntry {
            checked_at: 0,
            auth: AuthSummary {
                label: "external-provider".to_string(),
                quota_compatible: false,
            },
            result: Err("quota unavailable".to_string()),
        };
        let usage_cache = BTreeMap::from([
            ("usage".to_string(), usage_auth.clone()),
            ("both".to_string(), usage_auth),
        ]);
        let probe_cache = BTreeMap::from([
            ("probe".to_string(), probe.clone()),
            ("both".to_string(), probe),
        ]);
        let lookup =
            |name| runtime_profile_cached_auth_for_selection(name, &usage_cache, &probe_cache);

        assert!(lookup("missing").is_none());
        let source = lookup("probe").expect("probe auth should be selected");
        assert!(std::ptr::eq(
            source.label,
            probe_cache["probe"].auth.label.as_str()
        ));
        assert!(!source.quota_compatible);
        for name in ["usage", "both"] {
            let source = lookup(name).expect("usage auth should take precedence");
            assert_eq!(source.label, "chatgpt");
            assert!(source.quota_compatible);
        }
    }
}
