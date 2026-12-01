use anyhow::Result;
use chrono::Local;
use std::collections::BTreeMap;

use super::io::{
    read_versioned_json_file_with_backup_or_default, runtime_scores_file_path,
    runtime_scores_last_good_file_path, save_versioned_json_file_at_generation,
};
use crate::{AppPaths, ProfileEntry, RecoveredLoad, RecoveredVersionedLoad, RuntimeProfileHealth};
#[cfg(test)]
use crate::{AppState, AppStateIoExt};

pub(crate) use prodex_runtime_store::{
    compact_runtime_profile_scores, runtime_profile_score_profile_name,
};

pub(crate) fn merge_runtime_profile_scores(
    existing: &BTreeMap<String, RuntimeProfileHealth>,
    incoming: &BTreeMap<String, RuntimeProfileHealth>,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> BTreeMap<String, RuntimeProfileHealth> {
    prodex_runtime_store::merge_runtime_profile_scores(
        existing,
        incoming,
        profiles,
        Local::now().timestamp(),
    )
}

#[cfg(test)]
pub(crate) fn load_runtime_profile_scores(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<BTreeMap<String, RuntimeProfileHealth>> {
    Ok(load_runtime_profile_scores_with_recovery(paths, profiles)?.value)
}

pub(crate) fn load_runtime_profile_scores_with_recovery(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<RecoveredLoad<BTreeMap<String, RuntimeProfileHealth>>> {
    let loaded = load_versioned_runtime_profile_scores(paths, profiles)?;
    Ok(RecoveredLoad {
        value: loaded.value,
        recovered_from_backup: loaded.recovered_from_backup,
    })
}

pub(crate) fn load_versioned_runtime_profile_scores(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<RecoveredVersionedLoad<BTreeMap<String, RuntimeProfileHealth>>> {
    let mut loaded = read_versioned_json_file_with_backup_or_default(
        &runtime_scores_file_path(paths),
        &runtime_scores_last_good_file_path(paths),
    )?;
    loaded.value = compact_runtime_profile_scores(loaded.value, profiles, Local::now().timestamp());
    Ok(loaded)
}

#[cfg(test)]
pub(crate) fn save_runtime_profile_scores(
    paths: &AppPaths,
    scores: &BTreeMap<String, RuntimeProfileHealth>,
) -> Result<()> {
    let profiles = AppState::load(paths)
        .map(|state| state.profiles)
        .unwrap_or_default();
    save_runtime_profile_scores_for_profiles(paths, scores, &profiles)
}

#[cfg(test)]
pub(crate) fn save_runtime_profile_scores_for_profiles(
    paths: &AppPaths,
    scores: &BTreeMap<String, RuntimeProfileHealth>,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<()> {
    let observed_generation = load_versioned_runtime_profile_scores(paths, profiles)?.generation;
    save_runtime_profile_scores_at_generation(paths, scores, profiles, observed_generation)
}

pub(crate) fn save_runtime_profile_scores_at_generation(
    paths: &AppPaths,
    scores: &BTreeMap<String, RuntimeProfileHealth>,
    profiles: &BTreeMap<String, ProfileEntry>,
    observed_generation: u64,
) -> Result<()> {
    let compacted =
        compact_runtime_profile_scores(scores.clone(), profiles, Local::now().timestamp());
    save_versioned_json_file_at_generation(
        &runtime_scores_file_path(paths),
        &runtime_scores_last_good_file_path(paths),
        &compacted,
        observed_generation,
    )
}
