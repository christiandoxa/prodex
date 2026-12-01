#[cfg(test)]
use super::{AppState, AppStateIoExt};
use super::{
    ProfileEntry, RUNTIME_SIDECAR_STALE_SAVE_RETRY_LIMIT, RecoveredLoad, RecoveredVersionedLoad,
    RuntimeContinuationJournal, RuntimeContinuationStore, load_app_state_profiles_read_only,
    read_versioned_json_file_with_backup, remember_runtime_sidecar_generation,
    replace_versioned_json_file, runtime_continuation_compaction_policy,
    runtime_continuation_journal_file_path, runtime_continuation_journal_last_good_file_path,
    runtime_continuations_file_path, runtime_continuations_last_good_file_path,
    runtime_sidecar_generation_error_is_stale, runtime_take_fault_injection,
    save_versioned_json_file_at_generation, save_versioned_json_file_with_fence,
};
use anyhow::{Result, bail};
use chrono::Local;
use prodex_core::AppPaths;
use prodex_state::{HARD_BINDING_CONFLICT_PROFILE, ResponseProfileBinding};
use std::collections::BTreeMap;

pub(crate) use prodex_runtime_store::runtime_continuation_store_from_app_state;

#[cfg(test)]
thread_local! {
    pub(crate) static BEFORE_CONTINUATION_JOURNAL_WRITE: std::cell::Cell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::Cell::new(None) };
}

pub(crate) fn compact_runtime_continuation_store(
    continuations: RuntimeContinuationStore,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> RuntimeContinuationStore {
    prodex_runtime_store::compact_runtime_continuation_store(
        continuations,
        profiles,
        Local::now().timestamp(),
        runtime_continuation_compaction_policy(),
    )
}

pub(crate) fn merge_runtime_continuation_store(
    existing: &RuntimeContinuationStore,
    incoming: &RuntimeContinuationStore,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> RuntimeContinuationStore {
    prodex_runtime_store::merge_runtime_continuation_store(
        existing,
        incoming,
        profiles,
        Local::now().timestamp(),
        runtime_continuation_compaction_policy(),
    )
}

/// Profileless adapters are not entries in the user-managed profile registry.
/// Only the reserved adapter label with an explicitly profileless identity qualifies;
/// a deleted named profile (including one named `local`) must remain unavailable.
fn binding_has_profileless_owner(binding: &ResponseProfileBinding) -> bool {
    binding.profile_name == "local"
        && binding
            .binding_identity
            .as_ref()
            .is_some_and(|identity| identity.profile().is_none())
}

pub(super) fn rewrite_unavailable_binding_owners(
    bindings: &mut BTreeMap<String, ResponseProfileBinding>,
    profiles: &BTreeMap<String, ProfileEntry>,
) {
    for binding in bindings.values_mut() {
        if !profiles.contains_key(&binding.profile_name)
            && !binding_has_profileless_owner(binding)
            && !prodex_state::is_hard_binding_conflict_profile(&binding.profile_name)
        {
            binding.profile_name = HARD_BINDING_CONFLICT_PROFILE.to_string();
            binding.binding_identity = None;
        }
    }
}

pub(crate) fn rewrite_unavailable_profile_bindings(
    continuations: &mut RuntimeContinuationStore,
    profiles: &BTreeMap<String, ProfileEntry>,
) {
    for bindings in [
        &mut continuations.response_profile_bindings,
        &mut continuations.session_profile_bindings,
        &mut continuations.turn_state_bindings,
        &mut continuations.session_id_bindings,
    ] {
        rewrite_unavailable_binding_owners(bindings, profiles);
    }
}

pub(crate) fn load_runtime_continuations_with_recovery(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<RecoveredLoad<RuntimeContinuationStore>> {
    let path = runtime_continuations_file_path(paths);
    if !path.exists() && !runtime_continuations_last_good_file_path(paths).exists() {
        // A merge based on an absent sidecar must be fenced against its first write.
        remember_runtime_sidecar_generation(&path, 0);
        return Ok(RecoveredLoad {
            value: RuntimeContinuationStore::default(),
            recovered_from_backup: false,
        });
    }
    let loaded = read_versioned_json_file_with_backup::<RuntimeContinuationStore>(
        &path,
        &runtime_continuations_last_good_file_path(paths),
    )?;
    remember_runtime_sidecar_generation(&path, loaded.generation);
    Ok(RecoveredLoad {
        value: compact_runtime_continuation_store(loaded.value, profiles),
        recovered_from_backup: loaded.recovered_from_backup,
    })
}

pub(crate) fn save_runtime_continuations_for_profiles(
    paths: &AppPaths,
    continuations: &RuntimeContinuationStore,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<()> {
    check_runtime_continuations_save_fault()?;
    let path = runtime_continuations_file_path(paths);
    let compacted = compact_runtime_continuation_store(continuations.clone(), profiles);
    save_versioned_json_file_with_fence(
        &path,
        &runtime_continuations_last_good_file_path(paths),
        &compacted,
    )
}

pub(crate) fn reset_runtime_continuations(paths: &AppPaths) -> Result<()> {
    check_runtime_continuations_save_fault()?;
    replace_versioned_json_file(
        &runtime_continuations_file_path(paths),
        &runtime_continuations_last_good_file_path(paths),
        &RuntimeContinuationStore::default(),
    )
}

fn check_runtime_continuations_save_fault() -> Result<()> {
    if runtime_take_fault_injection("PRODEX_RUNTIME_FAULT_CONTINUATIONS_SAVE_ERROR_ONCE") {
        bail!("injected runtime continuations save failure");
    }
    Ok(())
}

pub(crate) fn load_runtime_continuation_journal_with_recovery(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<RecoveredLoad<RuntimeContinuationJournal>> {
    let loaded = load_versioned_runtime_continuation_journal(paths, profiles)?;
    Ok(RecoveredLoad {
        value: loaded.value,
        recovered_from_backup: loaded.recovered_from_backup,
    })
}

fn load_versioned_runtime_continuation_journal(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<RecoveredVersionedLoad<RuntimeContinuationJournal>> {
    let path = runtime_continuation_journal_file_path(paths);
    let backup_path = runtime_continuation_journal_last_good_file_path(paths);
    if !path.exists() && !backup_path.exists() {
        return Ok(RecoveredVersionedLoad {
            value: RuntimeContinuationJournal::default(),
            generation: 0,
            recovered_from_backup: false,
        });
    }
    let mut loaded =
        read_versioned_json_file_with_backup::<RuntimeContinuationJournal>(&path, &backup_path)?;
    loaded.value.continuations =
        compact_runtime_continuation_store(loaded.value.continuations, profiles);
    Ok(loaded)
}

#[cfg(test)]
pub(crate) fn save_runtime_continuation_journal(
    paths: &AppPaths,
    continuations: &RuntimeContinuationStore,
    saved_at: i64,
) -> Result<()> {
    let profiles = AppState::load(paths)
        .map(|state| state.profiles)
        .unwrap_or_default();
    save_runtime_continuation_journal_for_profiles(paths, continuations, &profiles, saved_at)
}

pub(crate) fn save_runtime_continuation_journal_for_profiles(
    paths: &AppPaths,
    continuations: &RuntimeContinuationStore,
    profiles: &BTreeMap<String, ProfileEntry>,
    saved_at: i64,
) -> Result<()> {
    let durable_profiles = load_app_state_profiles_read_only(paths)?;
    let profiles = durable_profiles.as_ref().unwrap_or(profiles);
    let mut incoming = compact_runtime_continuation_store(continuations.clone(), profiles);
    rewrite_unavailable_profile_bindings(&mut incoming, profiles);
    for attempt in 0..=RUNTIME_SIDECAR_STALE_SAVE_RETRY_LIMIT {
        let mut existing = load_versioned_runtime_continuation_journal(paths, profiles)?;
        rewrite_unavailable_profile_bindings(&mut existing.value.continuations, profiles);
        let journal = RuntimeContinuationJournal {
            saved_at: saved_at.max(existing.value.saved_at),
            continuations: merge_runtime_continuation_store(
                &existing.value.continuations,
                &incoming,
                profiles,
            ),
        };
        #[cfg(test)]
        if let Some(before_write) = BEFORE_CONTINUATION_JOURNAL_WRITE.take() {
            before_write();
        }
        match save_versioned_json_file_at_generation(
            &runtime_continuation_journal_file_path(paths),
            &runtime_continuation_journal_last_good_file_path(paths),
            &journal,
            existing.generation,
        ) {
            Ok(()) => return Ok(()),
            Err(err)
                if runtime_sidecar_generation_error_is_stale(&err)
                    && attempt < RUNTIME_SIDECAR_STALE_SAVE_RETRY_LIMIT =>
            {
                continue;
            }
            Err(err) => return Err(err),
        }
    }
    Ok(())
}
