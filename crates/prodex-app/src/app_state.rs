use anyhow::{Context, Result};
use chrono::Local;
use std::collections::BTreeMap;
use std::path::Path;

use crate::{
    AppPaths, AuthSummary, RecoveredLoad, acquire_state_file_lock, compact_app_state,
    load_json_file_with_backup, load_json_file_with_backup_read_only,
    load_json_file_with_backup_unlocked, read_auth_summary, state_last_good_file_path,
    write_state_json_atomic,
};

pub(crate) use prodex_state::{
    AppState, ProfileEntry, ProfileProvider, ResponseProfileBinding, activate_profile,
    prune_profile_bindings,
};

pub(crate) trait ProfileProviderExt {
    fn auth_summary(&self, codex_home: &Path) -> AuthSummary;
}

impl ProfileProviderExt for ProfileProvider {
    fn auth_summary(&self, codex_home: &Path) -> AuthSummary {
        match self {
            Self::Openai => read_auth_summary(codex_home),
            Self::Gemini { .. } => AuthSummary {
                label: "gemini-oauth-disabled".to_string(),
                quota_compatible: false,
            },
            Self::Anthropic { .. } => AuthSummary {
                label: "claude-oauth".to_string(),
                quota_compatible: false,
            },
            Self::Copilot { .. } => AuthSummary {
                label: "copilot".to_string(),
                quota_compatible: false,
            },
            Self::Kiro { .. } => AuthSummary {
                label: "kiro".to_string(),
                quota_compatible: false,
            },
            Self::Agy { .. } => AuthSummary {
                label: "agy".to_string(),
                quota_compatible: false,
            },
        }
    }
}

pub(crate) trait AppStateIoExt: Sized {
    fn load_with_recovery(paths: &AppPaths) -> Result<RecoveredLoad<Self>>;
    fn load_with_recovery_unlocked(paths: &AppPaths) -> Result<RecoveredLoad<Self>>;
    fn load(paths: &AppPaths) -> Result<Self>;
    fn load_and_repair(paths: &AppPaths) -> Result<Self>;
    fn save(&self, paths: &AppPaths) -> Result<()>;
    fn save_with_removed_profiles(&self, paths: &AppPaths, removed: &[String]) -> Result<()>;
}

impl AppStateIoExt for AppState {
    fn load_with_recovery(paths: &AppPaths) -> Result<RecoveredLoad<Self>> {
        if !paths.state_file.exists() && !state_last_good_file_path(paths).exists() {
            return Ok(RecoveredLoad {
                value: Self::default(),
                recovered_from_backup: false,
            });
        }
        let loaded = load_json_file_with_backup::<Self>(
            &paths.state_file,
            &state_last_good_file_path(paths),
        )?;
        Ok(RecoveredLoad {
            value: compact_app_state(loaded.value, Local::now().timestamp()),
            recovered_from_backup: loaded.recovered_from_backup,
        })
    }

    fn load_with_recovery_unlocked(paths: &AppPaths) -> Result<RecoveredLoad<Self>> {
        if !paths.state_file.exists() && !state_last_good_file_path(paths).exists() {
            return Ok(RecoveredLoad {
                value: Self::default(),
                recovered_from_backup: false,
            });
        }

        let loaded = load_json_file_with_backup_unlocked::<Self>(
            &paths.state_file,
            &state_last_good_file_path(paths),
        )?;
        Ok(RecoveredLoad {
            value: compact_app_state(loaded.value, Local::now().timestamp()),
            recovered_from_backup: loaded.recovered_from_backup,
        })
    }

    fn load(paths: &AppPaths) -> Result<Self> {
        Ok(Self::load_with_recovery(paths)?.value)
    }

    fn load_and_repair(paths: &AppPaths) -> Result<Self> {
        if !paths.state_file.exists() && !state_last_good_file_path(paths).exists() {
            return Ok(Self::default());
        }
        let _lock = acquire_state_file_lock(paths)?;
        let loaded = Self::load_with_recovery_unlocked(paths)?;
        let compacted = compact_app_state(loaded.value.clone(), Local::now().timestamp());
        if loaded.recovered_from_backup || compacted != loaded.value {
            write_app_state(paths, &compacted)?;
        }
        Ok(compacted)
    }

    fn save(&self, paths: &AppPaths) -> Result<()> {
        save_app_state(self, paths, &[])
    }

    fn save_with_removed_profiles(&self, paths: &AppPaths, removed: &[String]) -> Result<()> {
        save_app_state(self, paths, removed)
    }
}

/// Reads the durable profile registry without locking or repairing the state file.
pub(crate) fn load_app_state_profiles_read_only(
    paths: &AppPaths,
) -> Result<Option<BTreeMap<String, ProfileEntry>>> {
    let backup_path = state_last_good_file_path(paths);
    if !paths.state_file.exists() && !backup_path.exists() {
        return Ok(None);
    }

    let loaded = load_json_file_with_backup_read_only::<AppState>(&paths.state_file, &backup_path)?;
    Ok(Some(loaded.value.profiles))
}

fn save_app_state(state: &AppState, paths: &AppPaths, removed: &[String]) -> Result<()> {
    let _lock = acquire_state_file_lock(paths)?;
    let mut existing = AppState::load_with_recovery_unlocked(paths)?.value;
    let mut desired = state.clone();
    for profile_name in removed {
        existing.profiles.remove(profile_name);
        desired.profiles.remove(profile_name);
    }
    let merged = prodex_state::merge_app_state_for_save(existing, &desired);
    let merged = compact_app_state(merged, Local::now().timestamp());
    write_app_state(paths, &merged)
}

pub(crate) enum RuntimeLaunchProfileUpdate {
    RecordRun,
    RecordRunAndActivateIfUnchanged,
    ActivateForQuota,
}

/// Returns the profile name if this update activated an implicit fallback.
pub(crate) fn save_runtime_launch_profile_selection(
    paths: &AppPaths,
    observed: &mut AppState,
    profile_name: &str,
    update: RuntimeLaunchProfileUpdate,
) -> Result<Option<String>> {
    let _lock = acquire_state_file_lock(paths)?;
    let mut current = AppState::load_with_recovery_unlocked(paths)?.value;
    // Quota preflight runs outside the lock, so its selected profile must still match.
    anyhow::ensure!(
        observed
            .profiles
            .get(profile_name)
            .is_some_and(|profile| current.profiles.get(profile_name) == Some(profile)),
        "profile '{profile_name}' was removed or changed during runtime launch preparation"
    );

    match update {
        RuntimeLaunchProfileUpdate::RecordRun
        | RuntimeLaunchProfileUpdate::RecordRunAndActivateIfUnchanged => {
            crate::record_run_selection(&mut current, profile_name);
        }
        RuntimeLaunchProfileUpdate::ActivateForQuota => {
            activate_profile(&mut current, profile_name)
        }
    }
    let activated_fallback = if matches!(
        update,
        RuntimeLaunchProfileUpdate::RecordRunAndActivateIfUnchanged
    ) && current.active_profile == observed.active_profile
    {
        current.active_profile = Some(profile_name.to_string());
        current.active_profile.clone()
    } else {
        None
    };
    let current = compact_app_state(current, Local::now().timestamp());
    write_app_state(paths, &current)?;
    *observed = current;
    Ok(activated_fallback)
}

fn write_app_state(paths: &AppPaths, state: &AppState) -> Result<()> {
    let json = serde_json::to_string_pretty(state).context("failed to serialize prodex state")?;
    write_state_json_atomic(paths, &json)
}

pub(crate) fn repair_missing_active_profile(state: &mut AppState) -> Option<String> {
    if state
        .active_profile
        .as_deref()
        .is_some_and(|profile_name| state.profiles.contains_key(profile_name))
    {
        return None;
    }

    let selected = state.profiles.keys().next().cloned()?;
    state.active_profile = Some(selected.clone());
    Some(selected)
}

pub(crate) fn repair_missing_active_profile_and_save(
    paths: &AppPaths,
    state: &mut AppState,
) -> Result<Option<String>> {
    let repaired = repair_missing_active_profile(state);
    if repaired.is_some() {
        state.save(paths)?;
    }
    Ok(repaired)
}
