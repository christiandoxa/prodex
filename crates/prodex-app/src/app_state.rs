use anyhow::{Context, Result};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

use crate::{
    AppPaths, AuthSummary, RecoveredLoad, acquire_state_file_lock, compact_app_state,
    load_json_file_with_backup, load_json_file_with_backup_read_only,
    load_json_file_with_backup_unlocked, read_auth_summary, runtime_random_token,
    state_last_good_file_path, write_state_json_atomic,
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
    fn load(paths: &AppPaths) -> Result<Self>;
    fn load_and_repair(paths: &AppPaths) -> Result<Self>;
    fn save(&self, paths: &AppPaths) -> Result<()>;
    fn save_with_removed_profiles(&self, paths: &AppPaths, removed: &[String]) -> Result<()>;
}

#[derive(Serialize, Deserialize)]
struct AppStateDocument<S> {
    #[serde(flatten)]
    state: S,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    profile_registrations: BTreeMap<String, String>,
}

impl AppStateDocument<AppState> {
    fn into_state_and_registrations(mut self) -> (AppState, BTreeMap<String, String>) {
        self.profile_registrations
            .retain(|name, _| self.state.profiles.contains_key(name));
        (self.state, self.profile_registrations)
    }
}

#[derive(Default)]
pub(crate) struct ProfileRegistry {
    pub(crate) profiles: BTreeMap<String, ProfileEntry>,
    pub(crate) registrations: BTreeMap<String, String>,
}

impl ProfileRegistry {
    pub(crate) fn registration_changed(
        &self,
        name: &str,
        observed: &BTreeMap<String, String>,
    ) -> bool {
        self.profiles.contains_key(name) && observed.get(name) != self.registrations.get(name)
    }
}

#[derive(Default)]
pub(crate) struct RegisteredAppState {
    pub(crate) state: AppState,
    pub(crate) registrations: BTreeMap<String, String>,
}

impl RegisteredAppState {
    fn from_state_and_registry(state: AppState, registry: Option<&ProfileRegistry>) -> Self {
        Self {
            state,
            registrations: registry
                .map(|registry| registry.registrations.clone())
                .unwrap_or_default(),
        }
    }

    pub(crate) fn matches_profile(&self, name: &str, current: &ProfileRegistry) -> bool {
        self.state
            .profiles
            .get(name)
            .is_some_and(|profile| current.profiles.get(name) == Some(profile))
            && !current.registration_changed(name, &self.registrations)
    }
}

pub(crate) fn load_app_state_with_registration_recovery(
    paths: &AppPaths,
) -> Result<RecoveredLoad<(AppState, BTreeMap<String, String>)>> {
    let loaded = load_app_state_document(paths, load_json_file_with_backup)?;
    let value = loaded
        .value
        .map(|document| {
            let (state, registrations) = document.into_state_and_registrations();
            (
                compact_app_state(state, Local::now().timestamp()),
                registrations,
            )
        })
        .unwrap_or_default();
    Ok(RecoveredLoad {
        value,
        recovered_from_backup: loaded.recovered_from_backup,
    })
}

/// Loads the state and registry from one document while the caller holds the state file lock.
pub(crate) fn load_app_state_with_registry_unlocked(
    paths: &AppPaths,
) -> Result<RecoveredLoad<(AppState, Option<ProfileRegistry>)>> {
    let loaded = load_app_state_document(paths, load_json_file_with_backup_unlocked)?;
    let value = loaded
        .value
        .map(|document| {
            let (state, registrations) = document.into_state_and_registrations();
            let registry = ProfileRegistry {
                profiles: state.profiles.clone(),
                registrations,
            };
            (
                compact_app_state(state, Local::now().timestamp()),
                Some(registry),
            )
        })
        .unwrap_or_default();
    Ok(RecoveredLoad {
        value,
        recovered_from_backup: loaded.recovered_from_backup,
    })
}

pub(crate) fn load_registered_app_state_and_repair(paths: &AppPaths) -> Result<RegisteredAppState> {
    if !app_state_files_exist(&paths.state_file, &state_last_good_file_path(paths))? {
        return Ok(RegisteredAppState::default());
    }
    let _lock = acquire_state_file_lock(paths)?;
    let loaded = load_app_state_document(paths, load_json_file_with_backup_unlocked)?;
    let Some(document) = loaded.value else {
        return Ok(RegisteredAppState::default());
    };
    let (state, registrations) = document.into_state_and_registrations();
    let compacted = compact_app_state(state.clone(), Local::now().timestamp());
    if loaded.recovered_from_backup || compacted != state {
        let registry = ProfileRegistry {
            profiles: state.profiles,
            registrations: registrations.clone(),
        };
        write_app_state(paths, &compacted, Some(registry))?;
    }
    Ok(RegisteredAppState {
        state: compacted,
        registrations,
    })
}

impl AppStateIoExt for AppState {
    fn load_with_recovery(paths: &AppPaths) -> Result<RecoveredLoad<Self>> {
        let loaded = load_app_state_with_registration_recovery(paths)?;
        let (state, _) = loaded.value;
        Ok(RecoveredLoad {
            value: state,
            recovered_from_backup: loaded.recovered_from_backup,
        })
    }

    fn load(paths: &AppPaths) -> Result<Self> {
        Ok(Self::load_with_recovery(paths)?.value)
    }

    fn load_and_repair(paths: &AppPaths) -> Result<Self> {
        Ok(load_registered_app_state_and_repair(paths)?.state)
    }

    fn save(&self, paths: &AppPaths) -> Result<()> {
        save_app_state(self, paths, &[])
    }

    fn save_with_removed_profiles(&self, paths: &AppPaths, removed: &[String]) -> Result<()> {
        save_app_state(self, paths, removed)
    }
}

/// Reads the durable profile registry without locking or repairing the state file.
pub(crate) fn load_app_state_registry_read_only(
    paths: &AppPaths,
) -> Result<Option<ProfileRegistry>> {
    let loaded = load_app_state_document(paths, load_json_file_with_backup_read_only)?;
    Ok(loaded.value.map(|document| {
        let (state, registrations) = document.into_state_and_registrations();
        ProfileRegistry {
            profiles: state.profiles,
            registrations,
        }
    }))
}

fn load_app_state_document(
    paths: &AppPaths,
    load: impl FnOnce(&Path, &Path) -> Result<RecoveredLoad<AppStateDocument<AppState>>>,
) -> Result<RecoveredLoad<Option<AppStateDocument<AppState>>>> {
    let backup_path = state_last_good_file_path(paths);
    if !app_state_files_exist(&paths.state_file, &backup_path)? {
        return Ok(RecoveredLoad {
            value: None,
            recovered_from_backup: false,
        });
    }
    let loaded = load(&paths.state_file, &backup_path)?;
    Ok(RecoveredLoad {
        value: Some(loaded.value),
        recovered_from_backup: loaded.recovered_from_backup,
    })
}

fn app_state_files_exist(path: &Path, backup_path: &Path) -> Result<bool> {
    Ok(path
        .try_exists()
        .with_context(|| format!("failed to inspect {}", path.display()))?
        || backup_path
            .try_exists()
            .with_context(|| format!("failed to inspect {}", backup_path.display()))?)
}

fn save_app_state(state: &AppState, paths: &AppPaths, removed: &[String]) -> Result<()> {
    let _lock = acquire_state_file_lock(paths)?;
    let (mut existing, registry) = load_app_state_with_registry_unlocked(paths)?.value;
    let mut desired = state.clone();
    for profile_name in removed {
        existing.profiles.remove(profile_name);
        desired.profiles.remove(profile_name);
    }
    let merged = prodex_state::merge_app_state_for_save(existing, &desired);
    let merged = compact_app_state(merged, Local::now().timestamp());
    write_app_state(paths, &merged, registry)
}

pub(crate) enum RuntimeLaunchProfileUpdate {
    RecordRun,
    RecordRunAndActivateIfUnchanged,
    ActivateForQuota,
}

/// Returns the profile name if this update activated an implicit fallback.
pub(crate) fn save_runtime_launch_profile_selection(
    paths: &AppPaths,
    observed: &mut RegisteredAppState,
    profile_name: &str,
    update: RuntimeLaunchProfileUpdate,
) -> Result<Option<String>> {
    let _lock = acquire_state_file_lock(paths)?;
    let (mut current, registry) = load_app_state_with_registry_unlocked(paths)?.value;
    // Quota preflight runs outside the lock, so its selected registration must still match.
    anyhow::ensure!(
        registry
            .as_ref()
            .is_some_and(|registry| observed.matches_profile(profile_name, registry)),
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
    ) && current.active_profile == observed.state.active_profile
    {
        current.active_profile = Some(profile_name.to_string());
        current.active_profile.clone()
    } else {
        None
    };
    let current = compact_app_state(current, Local::now().timestamp());
    let registered = RegisteredAppState::from_state_and_registry(current, registry.as_ref());
    write_app_state(paths, &registered.state, registry)?;
    *observed = registered;
    Ok(activated_fallback)
}

fn write_app_state(
    paths: &AppPaths,
    state: &AppState,
    registry: Option<ProfileRegistry>,
) -> Result<()> {
    let json = serialize_app_state_for_save(state, registry)?;
    write_state_json_atomic(paths, &json)
}

/// Preserves registration identities from the registry read under the state file lock.
pub(crate) fn serialize_app_state_for_save(
    state: &AppState,
    previous: Option<ProfileRegistry>,
) -> Result<String> {
    let mut previous = previous.unwrap_or_default();
    previous
        .registrations
        .retain(|name, _| state.profiles.contains_key(name));
    for name in state.profiles.keys() {
        if !previous.profiles.contains_key(name) {
            previous
                .registrations
                .insert(name.clone(), runtime_random_token("profile-registration")?);
        }
    }
    serde_json::to_string_pretty(&AppStateDocument {
        state,
        profile_registrations: previous.registrations,
    })
    .context("failed to serialize prodex state")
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
