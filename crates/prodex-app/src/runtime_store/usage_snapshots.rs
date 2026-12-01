use anyhow::Result;
use chrono::Local;
use std::collections::BTreeMap;

use super::io::{
    read_versioned_json_file_with_backup_or_default, runtime_usage_snapshots_file_path,
    runtime_usage_snapshots_last_good_file_path, save_versioned_json_file_at_generation,
};
use crate::{
    AppPaths, ProfileEntry, RecoveredLoad, RecoveredVersionedLoad, RuntimeProfileUsageSnapshot,
};
#[cfg(test)]
use crate::{AppState, AppStateIoExt};

pub(crate) use prodex_runtime_store::compact_runtime_usage_snapshots;

pub(crate) fn merge_runtime_usage_snapshots(
    existing: &BTreeMap<String, RuntimeProfileUsageSnapshot>,
    incoming: &BTreeMap<String, RuntimeProfileUsageSnapshot>,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> BTreeMap<String, RuntimeProfileUsageSnapshot> {
    prodex_runtime_store::merge_runtime_usage_snapshots(
        existing,
        incoming,
        profiles,
        chrono::Local::now().timestamp(),
    )
}

pub(crate) fn load_runtime_usage_snapshots(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<BTreeMap<String, RuntimeProfileUsageSnapshot>> {
    Ok(load_runtime_usage_snapshots_with_recovery(paths, profiles)?.value)
}

pub(crate) fn load_runtime_usage_snapshots_with_recovery(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<RecoveredLoad<BTreeMap<String, RuntimeProfileUsageSnapshot>>> {
    let loaded = load_versioned_runtime_usage_snapshots(paths)?;
    Ok(RecoveredLoad {
        value: compact_runtime_usage_snapshots(loaded.value, profiles, Local::now().timestamp()),
        recovered_from_backup: loaded.recovered_from_backup,
    })
}

fn load_versioned_runtime_usage_snapshots(
    paths: &AppPaths,
) -> Result<RecoveredVersionedLoad<BTreeMap<String, RuntimeProfileUsageSnapshot>>> {
    read_versioned_json_file_with_backup_or_default(
        &runtime_usage_snapshots_file_path(paths),
        &runtime_usage_snapshots_last_good_file_path(paths),
    )
}

#[cfg(test)]
pub(crate) fn save_runtime_usage_snapshots(
    paths: &AppPaths,
    snapshots: &BTreeMap<String, RuntimeProfileUsageSnapshot>,
) -> Result<()> {
    let profiles = AppState::load(paths)
        .map(|state| state.profiles)
        .unwrap_or_default();
    let prepared = prepare_runtime_usage_snapshot_save(paths, snapshots, &profiles)?;
    persist_runtime_usage_snapshot_save(paths, &prepared)
}

pub(crate) struct PreparedRuntimeUsageSnapshotSave {
    snapshots: BTreeMap<String, RuntimeProfileUsageSnapshot>,
    generation: u64,
}

pub(crate) fn prepare_runtime_usage_snapshot_save(
    paths: &AppPaths,
    snapshots: &BTreeMap<String, RuntimeProfileUsageSnapshot>,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<PreparedRuntimeUsageSnapshotSave> {
    let loaded = load_versioned_runtime_usage_snapshots(paths)?;
    Ok(PreparedRuntimeUsageSnapshotSave {
        snapshots: merge_runtime_usage_snapshots(&loaded.value, snapshots, profiles),
        generation: loaded.generation,
    })
}

pub(crate) fn persist_runtime_usage_snapshot_save(
    paths: &AppPaths,
    prepared: &PreparedRuntimeUsageSnapshotSave,
) -> Result<()> {
    save_versioned_json_file_at_generation(
        &runtime_usage_snapshots_file_path(paths),
        &runtime_usage_snapshots_last_good_file_path(paths),
        &prepared.snapshots,
        prepared.generation,
    )
}
