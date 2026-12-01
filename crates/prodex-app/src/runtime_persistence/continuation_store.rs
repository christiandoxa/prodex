#[cfg(test)]
use super::{AppState, AppStateIoExt};
use super::{
    ProfileEntry, RUNTIME_SIDECAR_STALE_SAVE_RETRY_LIMIT, RecoveredLoad, RecoveredVersionedLoad,
    RuntimeContinuationJournal, RuntimeContinuationStore,
    read_versioned_json_file_with_backup_or_default, replace_versioned_json_file,
    runtime_continuation_compaction_policy, runtime_continuation_journal_file_path,
    runtime_continuation_journal_last_good_file_path, runtime_continuations_file_path,
    runtime_continuations_last_good_file_path, runtime_sidecar_generation_error_is_stale,
    runtime_take_fault_injection, save_versioned_json_file_at_generation,
    update_versioned_json_file_with_backup,
};
use crate::app_state::{ProfileRegistry, load_app_state_registry_read_only};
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

pub(super) fn discard_stale_profile_binding_owners(
    bindings: &mut BTreeMap<String, ResponseProfileBinding>,
    registry: &ProfileRegistry,
    observed: Option<&BTreeMap<String, String>>,
) {
    if let Some(observed) = observed {
        bindings.retain(|_, binding| {
            binding_has_profileless_owner(binding)
                || !registry.registration_changed(&binding.profile_name, observed)
        });
    }
}

pub(super) fn discard_stale_profile_continuations(
    continuations: &mut RuntimeContinuationStore,
    registry: &ProfileRegistry,
    observed: Option<&BTreeMap<String, String>>,
) {
    let Some(observed) = observed else {
        return;
    };
    let discard = |bindings: &mut BTreeMap<String, ResponseProfileBinding>,
                   statuses: &mut BTreeMap<String, _>,
                   mut release_epochs: Option<&mut BTreeMap<String, i64>>| {
        bindings.retain(|key, binding| {
            let current = binding_has_profileless_owner(binding)
                || !registry.registration_changed(&binding.profile_name, observed);
            if !current {
                statuses.remove(key);
                // An earlier registration cannot release a session owned by its replacement.
                if let Some(epochs) = &mut release_epochs {
                    epochs.remove(key);
                }
            }
            current
        });
    };
    discard(
        &mut continuations.response_profile_bindings,
        &mut continuations.statuses.response,
        None,
    );
    discard(
        &mut continuations.turn_state_bindings,
        &mut continuations.statuses.turn_state,
        None,
    );
    discard(
        &mut continuations.session_id_bindings,
        &mut continuations.statuses.session_id,
        Some(&mut continuations.statuses.session_release_epochs),
    );
    discard(
        &mut continuations.session_profile_bindings,
        &mut continuations.statuses.session_id,
        Some(&mut continuations.statuses.session_release_epochs),
    );
}

pub(crate) fn load_runtime_continuations_with_recovery(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<RecoveredLoad<RuntimeContinuationStore>> {
    let loaded = load_versioned_runtime_continuations(paths, profiles)?;
    Ok(RecoveredLoad {
        value: loaded.value,
        recovered_from_backup: loaded.recovered_from_backup,
    })
}

pub(crate) fn load_versioned_runtime_continuations(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<RecoveredVersionedLoad<RuntimeContinuationStore>> {
    let mut loaded = read_versioned_json_file_with_backup_or_default(
        &runtime_continuations_file_path(paths),
        &runtime_continuations_last_good_file_path(paths),
    )?;
    loaded.value = compact_runtime_continuation_store(loaded.value, profiles);
    Ok(loaded)
}

#[cfg(test)]
pub(crate) fn save_runtime_continuations_for_profiles(
    paths: &AppPaths,
    continuations: &RuntimeContinuationStore,
    profiles: &BTreeMap<String, ProfileEntry>,
) -> Result<()> {
    check_runtime_continuations_save_fault()?;
    let compacted = compact_runtime_continuation_store(continuations.clone(), profiles);
    replace_versioned_json_file(
        &runtime_continuations_file_path(paths),
        &runtime_continuations_last_good_file_path(paths),
        &compacted,
    )
}

pub(crate) fn save_runtime_continuations_at_generation(
    paths: &AppPaths,
    continuations: &RuntimeContinuationStore,
    profiles: &BTreeMap<String, ProfileEntry>,
    observed_generation: u64,
) -> Result<()> {
    check_runtime_continuations_save_fault()?;
    let compacted = compact_runtime_continuation_store(continuations.clone(), profiles);
    save_versioned_json_file_at_generation(
        &runtime_continuations_file_path(paths),
        &runtime_continuations_last_good_file_path(paths),
        &compacted,
        observed_generation,
    )
}

pub(crate) fn update_existing_runtime_continuations(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
    update: impl Fn(&mut RuntimeContinuationStore),
) -> Result<()> {
    let path = runtime_continuations_file_path(paths);
    let backup_path = runtime_continuations_last_good_file_path(paths);
    for attempt in 0..=RUNTIME_SIDECAR_STALE_SAVE_RETRY_LIMIT {
        if !path.exists() && !backup_path.exists() {
            return Ok(());
        }
        let mut loaded = load_versioned_runtime_continuations(paths, profiles)?;
        update(&mut loaded.value);
        match save_runtime_continuations_at_generation(
            paths,
            &loaded.value,
            profiles,
            loaded.generation,
        ) {
            Err(err)
                if runtime_sidecar_generation_error_is_stale(&err)
                    && attempt < RUNTIME_SIDECAR_STALE_SAVE_RETRY_LIMIT =>
            {
                continue;
            }
            result => return result,
        }
    }
    Ok(())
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
    let mut loaded = read_versioned_json_file_with_backup_or_default::<RuntimeContinuationJournal>(
        &runtime_continuation_journal_file_path(paths),
        &runtime_continuation_journal_last_good_file_path(paths),
    )?;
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

#[cfg(test)]
pub(crate) fn save_runtime_continuation_journal_for_profiles(
    paths: &AppPaths,
    continuations: &RuntimeContinuationStore,
    profiles: &BTreeMap<String, ProfileEntry>,
    saved_at: i64,
) -> Result<()> {
    save_runtime_continuation_journal_with_registrations(
        paths,
        continuations,
        profiles,
        None,
        saved_at,
    )
}

pub(crate) fn save_runtime_continuation_journal_with_registrations(
    paths: &AppPaths,
    continuations: &RuntimeContinuationStore,
    profiles: &BTreeMap<String, ProfileEntry>,
    observed_profile_registrations: Option<&BTreeMap<String, String>>,
    saved_at: i64,
) -> Result<()> {
    update_runtime_continuation_journal(paths, profiles, observed_profile_registrations, |_| {
        Some(RuntimeContinuationJournal {
            saved_at,
            continuations: continuations.clone(),
        })
    })
}

pub(crate) fn update_existing_runtime_continuation_journal(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
    update: impl FnOnce(&mut RuntimeContinuationJournal),
) -> Result<()> {
    update_runtime_continuation_journal(paths, profiles, None, |existing| {
        let mut incoming = existing?.clone();
        incoming.continuations =
            compact_runtime_continuation_store(incoming.continuations, profiles);
        update(&mut incoming);
        Some(incoming)
    })
}

fn update_runtime_continuation_journal(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
    observed_profile_registrations: Option<&BTreeMap<String, String>>,
    prepare_incoming: impl FnOnce(
        Option<&RuntimeContinuationJournal>,
    ) -> Option<RuntimeContinuationJournal>,
) -> Result<()> {
    #[cfg(test)]
    if let Some(before_write) = BEFORE_CONTINUATION_JOURNAL_WRITE.take() {
        before_write();
    }

    update_versioned_json_file_with_backup(
        &runtime_continuation_journal_file_path(paths),
        &runtime_continuation_journal_last_good_file_path(paths),
        |existing| {
            let Some(mut incoming) = prepare_incoming(existing.as_ref()) else {
                return Ok(None);
            };
            // Profile removal commits the registry before acquiring the journal lock.
            // Read it under the journal lock without taking the state lock used by session cleanup.
            let registry = load_app_state_registry_read_only(paths)?;
            if let Some(registry) = &registry {
                discard_stale_profile_continuations(
                    &mut incoming.continuations,
                    registry,
                    observed_profile_registrations,
                );
            }
            let profiles = registry
                .as_ref()
                .map_or(profiles, |registry| &registry.profiles);
            let prepare = |mut journal: RuntimeContinuationJournal| {
                journal.continuations =
                    compact_runtime_continuation_store(journal.continuations, profiles);
                rewrite_unavailable_profile_bindings(&mut journal.continuations, profiles);
                journal
            };
            let existing = prepare(existing.unwrap_or_default());
            let incoming = prepare(incoming);
            Ok(Some(RuntimeContinuationJournal {
                saved_at: incoming.saved_at.max(existing.saved_at),
                continuations: merge_runtime_continuation_store(
                    &existing.continuations,
                    &incoming.continuations,
                    profiles,
                ),
            }))
        },
    )
}
