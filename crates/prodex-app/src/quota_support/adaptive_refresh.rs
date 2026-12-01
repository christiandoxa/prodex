use super::{ProviderQuotaSnapshot, QuotaReport};
#[cfg(test)]
use crate::load_runtime_usage_snapshots;
use crate::{
    AppPaths, AppState, AppStateIoExt, ProfileEntry, RuntimeProfileUsageSnapshot,
    last_good_file_path, persist_runtime_usage_snapshot_save, prepare_runtime_usage_snapshot_save,
    read_versioned_json_file_with_backup, replace_versioned_json_file,
    runtime_sidecar_generation_error_is_stale,
};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

const QUOTA_WATCH_RUNTIME_USAGE_CACHE_FILE: &str = "quota-watch-runtime-usage-cache.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct QuotaWatchRuntimeUsageCache {
    updated_at: i64,
    alive_until: i64,
    snapshots: BTreeMap<String, RuntimeProfileUsageSnapshot>,
}

pub(crate) struct LiveQuotaWatchRuntimeUsageCache {
    pub(crate) snapshots: BTreeMap<String, RuntimeProfileUsageSnapshot>,
    alive_until: i64,
}

impl LiveQuotaWatchRuntimeUsageCache {
    pub(crate) fn refresh_interval_at(&self, now: i64) -> Duration {
        Duration::from_secs(
            prodex_mojo_core::quota_watch_policy::cache_remaining_seconds(self.alive_until, now)
                .expect("Mojo quota-watch remaining interval policy failed"),
        )
    }
}

pub(crate) fn save_quota_watch_runtime_usage_cache(
    paths: &AppPaths,
    reports: &[QuotaReport],
    refresh_interval: Duration,
) {
    let snapshots = reports
        .iter()
        .filter_map(quota_report_runtime_usage_snapshot)
        .collect::<BTreeMap<_, _>>();
    if let Ok(state) = AppState::load(paths) {
        persist_openai_runtime_usage_snapshots(paths, &state.profiles, &snapshots);
    }
    let now = Local::now().timestamp();
    let cache = QuotaWatchRuntimeUsageCache {
        updated_at: now,
        alive_until: prodex_mojo_core::quota_watch_policy::cache_alive_until(
            now,
            refresh_interval.as_secs(),
        )
        .expect("Mojo quota-watch cache lifetime policy failed"),
        snapshots,
    };
    let path = quota_watch_runtime_usage_cache_path(paths);
    let _ = replace_versioned_json_file(&path, &last_good_file_path(&path), &cache);
}

pub(crate) fn save_openai_quota_runtime_usage_snapshots(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
    reports: &[QuotaReport],
) {
    let snapshots = reports
        .iter()
        .filter_map(quota_report_runtime_usage_snapshot)
        .collect::<BTreeMap<_, _>>();
    persist_openai_runtime_usage_snapshots(paths, profiles, &snapshots);
}

pub(crate) fn save_openai_quota_runtime_usage_snapshot(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
    profile_name: &str,
    quota: &ProviderQuotaSnapshot,
) {
    let Some(snapshot) = provider_quota_runtime_usage_snapshot(quota, Local::now().timestamp())
    else {
        return;
    };
    persist_openai_runtime_usage_snapshots(
        paths,
        profiles,
        &BTreeMap::from([(profile_name.to_string(), snapshot)]),
    );
}

fn persist_openai_runtime_usage_snapshots(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
    incoming: &BTreeMap<String, RuntimeProfileUsageSnapshot>,
) {
    if incoming.is_empty() {
        return;
    }
    for _ in 0..2 {
        let Ok(prepared) = prepare_runtime_usage_snapshot_save(paths, incoming, profiles) else {
            return;
        };
        match persist_runtime_usage_snapshot_save(paths, &prepared) {
            Ok(()) => return,
            Err(error) if runtime_sidecar_generation_error_is_stale(&error) => continue,
            Err(_) => return,
        }
    }
}

pub(crate) fn load_live_quota_watch_runtime_usage_cache(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
    now: i64,
) -> Option<LiveQuotaWatchRuntimeUsageCache> {
    let path = quota_watch_runtime_usage_cache_path(paths);
    if !path.exists() && !last_good_file_path(&path).exists() {
        return None;
    }
    let cache = read_versioned_json_file_with_backup::<QuotaWatchRuntimeUsageCache>(
        &path,
        &last_good_file_path(&path),
    )
    .ok()?
    .value;
    if !prodex_mojo_core::quota_watch_policy::cache_is_live(cache.alive_until, now)
        .expect("Mojo quota-watch cache expiration policy failed")
    {
        return None;
    }
    let snapshots = cache
        .snapshots
        .into_iter()
        .filter(|(name, _)| profiles.contains_key(name))
        .collect::<BTreeMap<_, _>>();
    Some(LiveQuotaWatchRuntimeUsageCache {
        snapshots,
        alive_until: cache.alive_until,
    })
}

pub(crate) fn quota_watch_detail_refresh_interval_for_cached_openai(
    reset_windows: &[i64],
    watch: bool,
    profile_count: usize,
    now: i64,
) -> Duration {
    Duration::from_secs(
        prodex_mojo_core::quota_watch_policy::refresh_seconds(
            reset_windows,
            watch,
            profile_count,
            now,
        )
        .expect("Mojo quota-watch refresh schedule policy failed"),
    )
}

fn quota_watch_runtime_usage_cache_path(paths: &AppPaths) -> PathBuf {
    paths.root.join(QUOTA_WATCH_RUNTIME_USAGE_CACHE_FILE)
}

fn quota_report_runtime_usage_snapshot(
    report: &QuotaReport,
) -> Option<(String, RuntimeProfileUsageSnapshot)> {
    Some((
        report.name.clone(),
        provider_quota_runtime_usage_snapshot(report.result.as_ref().ok()?, report.fetched_at)?,
    ))
}

fn provider_quota_runtime_usage_snapshot(
    quota: &ProviderQuotaSnapshot,
    checked_at: i64,
) -> Option<RuntimeProfileUsageSnapshot> {
    let ProviderQuotaSnapshot::OpenAi(usage) = quota else {
        return None;
    };
    let mut snapshot = prodex_runtime_quota::runtime_profile_usage_snapshot_from_usage(usage);
    snapshot.checked_at = checked_at;
    Some(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ProfileProvider, RuntimeQuotaWindowStatus};
    use prodex_quota::UsageResponse;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_paths() -> AppPaths {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "prodex-quota-watch-cache-test-{}-{nanos}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        AppPaths {
            state_file: root.join("state.json"),
            managed_profiles_root: root.join("profiles"),
            shared_codex_root: root.join("codex"),
            legacy_shared_codex_root: root.join("shared"),
            root,
        }
    }

    fn profile(paths: &AppPaths) -> ProfileEntry {
        ProfileEntry {
            codex_home: paths.root.join("codex-home"),
            managed: true,
            email: None,
            provider: ProfileProvider::Openai,
        }
    }

    fn snapshot() -> RuntimeProfileUsageSnapshot {
        RuntimeProfileUsageSnapshot {
            checked_at: 0,
            plan_type: None,
            five_hour_status: RuntimeQuotaWindowStatus::Ready,
            five_hour_remaining_percent: 80,
            five_hour_reset_at: i64::MAX,
            weekly_status: RuntimeQuotaWindowStatus::Ready,
            weekly_remaining_percent: 80,
            weekly_reset_at: i64::MAX,
        }
    }

    #[test]
    fn cached_openai_refresh_interval_preserves_window_and_profile_precedence() {
        let interval = quota_watch_detail_refresh_interval_for_cached_openai;
        assert_eq!(interval(&[], false, 1, 100), Duration::from_secs(45));
        assert_eq!(interval(&[], true, 1, 100), Duration::from_secs(10));
        assert_eq!(interval(&[220], false, 1, 100), Duration::from_secs(5));
        assert_eq!(interval(&[221], false, 1, 100), Duration::from_secs(10));
        assert_eq!(interval(&[1001], false, 1, 100), Duration::from_secs(45));
        assert_eq!(interval(&[220], true, 101, 100), Duration::from_secs(202));
        assert_eq!(
            interval(&[i64::MAX], false, 1, i64::MAX),
            Duration::from_secs(5)
        );
        assert_eq!(
            interval(&[], false, usize::MAX, 100),
            Duration::from_secs(u64::MAX)
        );
    }

    #[test]
    fn live_cache_remaining_interval_preserves_expiry_and_saturation() {
        let cache = LiveQuotaWatchRuntimeUsageCache {
            snapshots: BTreeMap::new(),
            alive_until: 20,
        };
        assert_eq!(cache.refresh_interval_at(19), Duration::from_secs(1));
        assert_eq!(cache.refresh_interval_at(5), Duration::from_secs(15));
        assert_eq!(cache.refresh_interval_at(21), Duration::from_secs(1));
        let huge = LiveQuotaWatchRuntimeUsageCache {
            snapshots: BTreeMap::new(),
            alive_until: i64::MAX,
        };
        assert_eq!(
            huge.refresh_interval_at(i64::MIN),
            Duration::from_secs(i64::MAX as u64)
        );
    }

    #[test]
    fn one_shot_openai_quota_updates_runtime_usage_snapshot() {
        let paths = test_paths();
        let profiles = BTreeMap::from([("main".to_string(), profile(&paths))]);
        let checked_at = Local::now().timestamp();
        let quota = ProviderQuotaSnapshot::OpenAi(UsageResponse {
            email: Some("test@example.com".to_string()),
            plan_type: Some("plus".to_string()),
            rate_limit: None,
            code_review_rate_limit: None,
            rate_limit_reset_credits: None,
            additional_rate_limits: Vec::new(),
        });

        save_openai_quota_runtime_usage_snapshot(&paths, &profiles, "main", &quota);

        let snapshots = load_runtime_usage_snapshots(&paths, &profiles).unwrap();
        let saved = snapshots.get("main").expect("snapshot should be saved");
        assert!(saved.checked_at >= checked_at);
        assert_eq!(saved.plan_type.as_deref(), Some("plus"));
        let _ = fs::remove_dir_all(paths.root);
    }

    #[test]
    fn live_quota_watch_cache_uses_writer_schedule() {
        let paths = test_paths();
        let mut snapshots = BTreeMap::new();
        snapshots.insert("main".to_string(), snapshot());
        snapshots.insert("other".to_string(), snapshot());
        let cache = QuotaWatchRuntimeUsageCache {
            updated_at: 0,
            alive_until: 20,
            snapshots,
        };
        let path = quota_watch_runtime_usage_cache_path(&paths);
        replace_versioned_json_file(&path, &last_good_file_path(&path), &cache).unwrap();

        let profiles = BTreeMap::from([("main".to_string(), profile(&paths))]);
        let live = load_live_quota_watch_runtime_usage_cache(&paths, &profiles, 5).unwrap();

        assert!(live.snapshots.contains_key("main"));
        assert!(!live.snapshots.contains_key("other"));
        assert!(load_live_quota_watch_runtime_usage_cache(&paths, &profiles, 21).is_none());
    }

    #[test]
    fn quota_watch_can_refresh_after_another_process_writes() {
        let paths = test_paths();
        let path = quota_watch_runtime_usage_cache_path(&paths);
        let backup = last_good_file_path(&path);
        save_quota_watch_runtime_usage_cache(&paths, &[], Duration::from_secs(5));
        let initial =
            read_versioned_json_file_with_backup::<QuotaWatchRuntimeUsageCache>(&path, &backup)
                .unwrap();

        let mut peer = initial.value;
        peer.alive_until = i64::MAX;
        crate::write_versioned_json_file_with_backup(&path, &backup, initial.generation + 1, &peer)
            .unwrap();

        let refresh_interval = Duration::from_secs(60);
        save_quota_watch_runtime_usage_cache(&paths, &[], refresh_interval);
        let saved =
            read_versioned_json_file_with_backup::<QuotaWatchRuntimeUsageCache>(&path, &backup)
                .unwrap();
        let _ = fs::remove_dir_all(paths.root);

        assert_eq!(saved.generation, initial.generation + 2);
        let expected_alive_until = prodex_mojo_core::quota_watch_policy::cache_alive_until(
            saved.value.updated_at,
            refresh_interval.as_secs(),
        )
        .unwrap();
        assert_eq!(saved.value.alive_until, expected_alive_until);
    }
}
