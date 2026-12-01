use anyhow::Result;
use chrono::Local;
use std::collections::BTreeMap;

use super::io::{
    read_versioned_json_file_with_backup_or_default, runtime_backoffs_file_path,
    runtime_backoffs_last_good_file_path, save_versioned_json_file_at_generation,
};
use crate::{
    AppPaths, ProfileEntry, RecoveredLoad, RecoveredVersionedLoad, RuntimeProfileBackoffs,
};
#[cfg(test)]
use crate::{AppState, AppStateIoExt};

pub(crate) use prodex_runtime_store::compact_runtime_profile_backoffs;

pub(crate) fn merge_runtime_profile_backoffs(
    existing: &RuntimeProfileBackoffs,
    incoming: &RuntimeProfileBackoffs,
    profiles: &BTreeMap<String, ProfileEntry>,
    now: i64,
) -> RuntimeProfileBackoffs {
    prodex_runtime_store::merge_runtime_profile_backoffs(existing, incoming, profiles, now)
}

#[cfg(test)]
pub(crate) fn load_runtime_profile_backoffs(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<RuntimeProfileBackoffs> {
    Ok(load_runtime_profile_backoffs_with_recovery(paths, profiles)?.value)
}

pub(crate) fn load_runtime_profile_backoffs_with_recovery(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<RecoveredLoad<RuntimeProfileBackoffs>> {
    let loaded = load_versioned_runtime_profile_backoffs(paths, profiles)?;
    Ok(RecoveredLoad {
        value: loaded.value,
        recovered_from_backup: loaded.recovered_from_backup,
    })
}

pub(crate) fn load_versioned_runtime_profile_backoffs(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<RecoveredVersionedLoad<RuntimeProfileBackoffs>> {
    let mut loaded = read_versioned_json_file_with_backup_or_default(
        &runtime_backoffs_file_path(paths),
        &runtime_backoffs_last_good_file_path(paths),
    )?;
    loaded.value =
        compact_runtime_profile_backoffs(loaded.value, profiles, Local::now().timestamp());
    Ok(loaded)
}

#[cfg(test)]
pub(crate) fn save_runtime_profile_backoffs(
    paths: &AppPaths,
    backoffs: &RuntimeProfileBackoffs,
) -> Result<()> {
    let profiles = AppState::load(paths)
        .map(|state| state.profiles)
        .unwrap_or_default();
    save_runtime_profile_backoffs_for_profiles(paths, backoffs, &profiles)
}

#[cfg(test)]
pub(crate) fn save_runtime_profile_backoffs_for_profiles(
    paths: &AppPaths,
    backoffs: &RuntimeProfileBackoffs,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<()> {
    let observed_generation = load_versioned_runtime_profile_backoffs(paths, profiles)?.generation;
    save_runtime_profile_backoffs_at_generation(paths, backoffs, profiles, observed_generation)
}

pub(crate) fn save_runtime_profile_backoffs_at_generation(
    paths: &AppPaths,
    backoffs: &RuntimeProfileBackoffs,
    profiles: &BTreeMap<String, ProfileEntry>,
    observed_generation: u64,
) -> Result<()> {
    let compacted =
        compact_runtime_profile_backoffs(backoffs.clone(), profiles, Local::now().timestamp());
    save_versioned_json_file_at_generation(
        &runtime_backoffs_file_path(paths),
        &runtime_backoffs_last_good_file_path(paths),
        &compacted,
        observed_generation,
    )
}
