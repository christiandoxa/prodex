use super::*;
use crate::app_state::{
    ProfileRegistry, load_app_state_with_registry_unlocked, serialize_app_state_for_save,
};

struct PreparedRuntimeStateSnapshotSave {
    state: AppState,
    continuations: RecoveredVersionedLoad<RuntimeContinuationStore>,
    json: String,
    profile_scores: RecoveredVersionedLoad<BTreeMap<String, RuntimeProfileHealth>>,
    usage_snapshots: PreparedRuntimeUsageSnapshotSave,
    backoffs: RecoveredVersionedLoad<RuntimeProfileBackoffs>,
}

struct PreparedRuntimeStateSelectedSnapshotSave {
    profiles: BTreeMap<String, ProfileEntry>,
    continuations: Option<RecoveredVersionedLoad<RuntimeContinuationStore>>,
    json: Option<String>,
    profile_scores: Option<RecoveredVersionedLoad<BTreeMap<String, RuntimeProfileHealth>>>,
    usage_snapshots: Option<PreparedRuntimeUsageSnapshotSave>,
    backoffs: Option<RecoveredVersionedLoad<RuntimeProfileBackoffs>>,
}

fn prepare_runtime_snapshot_state(
    state: &mut AppState,
    registry: &ProfileRegistry,
    observed_profile_registrations: Option<&BTreeMap<String, String>>,
) {
    for bindings in [
        &mut state.response_profile_bindings,
        &mut state.session_profile_bindings,
    ] {
        discard_stale_profile_binding_owners(bindings, registry, observed_profile_registrations);
        super::continuation_store::rewrite_unavailable_binding_owners(bindings, &registry.profiles);
    }
    state.profiles.clone_from(&registry.profiles);
}

fn runtime_selected_snapshot_for_save(
    snapshot: &RuntimeStateSaveSelectedSnapshot,
    registry: Option<&ProfileRegistry>,
    observed_profile_registrations: Option<&BTreeMap<String, String>>,
) -> RuntimeStateSaveSelectedSnapshot {
    let mut snapshot = snapshot.clone();
    let Some(registry) = registry else {
        return snapshot;
    };
    if let Some(state) = snapshot.state.as_mut() {
        prepare_runtime_snapshot_state(state, registry, observed_profile_registrations);
    }
    if let Some(profiles) = snapshot.profiles.as_mut() {
        profiles.clone_from(&registry.profiles);
    }
    if let Some(continuations) = snapshot.continuations.as_mut() {
        discard_stale_profile_continuations(
            continuations,
            registry,
            observed_profile_registrations,
        );
        rewrite_unavailable_profile_bindings(continuations, &registry.profiles);
    }
    snapshot
}

pub(crate) struct RuntimeStateSnapshotSaveInput<'a> {
    pub(crate) paths: &'a AppPaths,
    pub(crate) snapshot: &'a AppState,
    pub(crate) observed_profile_registrations: Option<&'a BTreeMap<String, String>>,
    pub(crate) continuations: &'a RuntimeContinuationStore,
    pub(crate) profile_scores: &'a BTreeMap<String, RuntimeProfileHealth>,
    pub(crate) usage_snapshots: &'a BTreeMap<String, RuntimeProfileUsageSnapshot>,
    pub(crate) backoffs: &'a RuntimeProfileBackoffs,
    pub(crate) revision: u64,
    pub(crate) latest_revision: &'a AtomicU64,
}

pub(crate) fn save_runtime_state_snapshot_if_latest(
    input: RuntimeStateSnapshotSaveInput<'_>,
) -> Result<bool> {
    save_latest_runtime_snapshot(
        input.paths,
        input.revision,
        input.latest_revision,
        || prepare_runtime_state_snapshot_save(&input),
        |prepared| persist_runtime_state_snapshot_save(input.paths, prepared),
    )
}

pub(crate) fn save_runtime_state_selected_snapshot_if_latest(
    snapshot: &RuntimeStateSaveSelectedSnapshot,
    revision: u64,
    latest_revision: &AtomicU64,
    observed_profile_registrations: Option<&BTreeMap<String, String>>,
) -> Result<bool> {
    save_latest_runtime_snapshot(
        &snapshot.paths,
        revision,
        latest_revision,
        || prepare_runtime_state_selected_snapshot_save(snapshot, observed_profile_registrations),
        |prepared| persist_runtime_state_selected_snapshot_save(&snapshot.paths, prepared),
    )
}

fn save_latest_runtime_snapshot<T>(
    paths: &AppPaths,
    revision: u64,
    latest_revision: &AtomicU64,
    prepare: impl Fn() -> Result<T>,
    persist: impl Fn(&T) -> Result<()>,
) -> Result<bool> {
    let is_latest = || {
        prodex_runtime_state::runtime_state_snapshot_is_latest_revision(latest_revision, revision)
    };
    for attempt in 0..=RUNTIME_SIDECAR_STALE_SAVE_RETRY_LIMIT {
        if !is_latest() {
            return Ok(false);
        }

        let _lock = acquire_state_file_lock(paths)?;

        if !is_latest() {
            return Ok(false);
        }

        let prepared = prepare()?;

        if !is_latest() {
            return Ok(false);
        }

        match persist(&prepared) {
            Ok(()) => return Ok(true),
            Err(err)
                if runtime_sidecar_generation_error_is_stale(&err)
                    && attempt < RUNTIME_SIDECAR_STALE_SAVE_RETRY_LIMIT =>
            {
                continue;
            }
            Err(err) => return Err(err),
        }
    }
    Ok(false)
}

fn prepare_runtime_state_snapshot_save(
    input: &RuntimeStateSnapshotSaveInput<'_>,
) -> Result<PreparedRuntimeStateSnapshotSave> {
    let paths = input.paths;
    let (existing, registry) = load_app_state_with_registry_unlocked(paths)?.value;
    let (state, continuations) =
        merge_runtime_state_and_continuations_for_save(input, existing, registry.as_ref())?;
    let json = serialize_app_state_for_save(&state, registry)?;
    let profile_scores =
        merge_runtime_profile_scores_for_save(paths, &state.profiles, input.profile_scores)?;
    let usage_snapshots =
        prepare_runtime_usage_snapshot_save(paths, input.usage_snapshots, &state.profiles)?;
    let backoffs = merge_runtime_backoffs_for_save(paths, &state.profiles, input.backoffs)?;

    Ok(PreparedRuntimeStateSnapshotSave {
        state,
        continuations,
        json,
        profile_scores,
        usage_snapshots,
        backoffs,
    })
}

fn prepare_runtime_state_selected_snapshot_save(
    snapshot: &RuntimeStateSaveSelectedSnapshot,
    observed_profile_registrations: Option<&BTreeMap<String, String>>,
) -> Result<PreparedRuntimeStateSelectedSnapshotSave> {
    let now = Local::now().timestamp();
    let state_policy = app_state_compaction_policy();
    let continuation_policy = runtime_continuation_compaction_policy();
    let prepare_plan = prodex_runtime_store::runtime_state_selected_snapshot_prepare_plan(snapshot);
    let (existing_state, registry) = load_app_state_with_registry_unlocked(&snapshot.paths)?.value;
    let existing_state =
        (prepare_plan.load.needs_existing_state || registry.is_some()).then_some(&existing_state);
    let snapshot = runtime_selected_snapshot_for_save(
        snapshot,
        registry.as_ref(),
        observed_profile_registrations,
    );
    let profiles_for_continuation_load =
        prodex_runtime_store::runtime_state_selected_snapshot_profiles_for_merge(
            &snapshot,
            existing_state,
            now,
            state_policy,
        )
        .context("invalid runtime state selected snapshot merge plan")?;
    let mut existing_continuations = if prepare_plan.load.needs_existing_continuations {
        Some(load_versioned_runtime_continuations(
            &snapshot.paths,
            &profiles_for_continuation_load,
        )?)
    } else {
        None
    };
    if let Some(existing_continuations) = existing_continuations.as_mut() {
        rewrite_unavailable_profile_bindings(
            &mut existing_continuations.value,
            &profiles_for_continuation_load,
        );
    }
    let merged = prodex_runtime_store::merge_runtime_state_selected_snapshot_sections(
        &snapshot,
        existing_state,
        existing_continuations.as_ref().map(|loaded| &loaded.value),
        now,
        state_policy,
        continuation_policy,
    )
    .context("invalid runtime state selected snapshot merge plan")?;
    let continuations = match merged.continuations {
        Some(value) => {
            let mut loaded = existing_continuations
                .context("selected snapshot continuation write has no observed generation")?;
            loaded.value = value;
            Some(loaded)
        }
        None => None,
    };

    let json = if prepare_plan.writes_state {
        Some(serialize_app_state_for_save(
            merged
                .state
                .as_ref()
                .context("selected snapshot state section missing after merge")?,
            registry,
        )?)
    } else {
        None
    };
    let profile_scores = if prepare_plan.writes_profile_scores {
        Some(merge_runtime_profile_scores_for_save(
            &snapshot.paths,
            &merged.profiles,
            snapshot
                .profile_scores
                .as_ref()
                .context("selected snapshot profile scores section missing")?,
        )?)
    } else {
        None
    };
    let usage_snapshots = if prepare_plan.writes_usage_snapshots {
        Some(prepare_runtime_usage_snapshot_save(
            &snapshot.paths,
            snapshot
                .usage_snapshots
                .as_ref()
                .context("selected snapshot usage snapshots section missing")?,
            &merged.profiles,
        )?)
    } else {
        None
    };
    let backoffs = if prepare_plan.writes_backoffs {
        Some(merge_runtime_backoffs_for_save(
            &snapshot.paths,
            &merged.profiles,
            snapshot
                .backoffs
                .as_ref()
                .context("selected snapshot backoffs section missing")?,
        )?)
    } else {
        None
    };

    Ok(PreparedRuntimeStateSelectedSnapshotSave {
        profiles: merged.profiles,
        continuations,
        json,
        profile_scores,
        usage_snapshots,
        backoffs,
    })
}

fn merge_runtime_state_and_continuations_for_save(
    input: &RuntimeStateSnapshotSaveInput<'_>,
    existing: AppState,
    registry: Option<&ProfileRegistry>,
) -> Result<(AppState, RecoveredVersionedLoad<RuntimeContinuationStore>)> {
    let mut snapshot = input.snapshot.clone();
    let mut continuations = input.continuations.clone();
    if let Some(registry) = registry {
        prepare_runtime_snapshot_state(
            &mut snapshot,
            registry,
            input.observed_profile_registrations,
        );
        discard_stale_profile_continuations(
            &mut continuations,
            registry,
            input.observed_profile_registrations,
        );
    }
    let continuation_profiles = &snapshot.profiles;
    let now = Local::now().timestamp();
    rewrite_unavailable_profile_bindings(&mut continuations, continuation_profiles);
    let mut existing_continuations =
        load_versioned_runtime_continuations(input.paths, continuation_profiles)?;
    rewrite_unavailable_profile_bindings(&mut existing_continuations.value, continuation_profiles);
    let merged = prodex_runtime_store::merge_runtime_state_and_continuations_for_save(
        existing,
        &snapshot,
        &existing_continuations.value,
        &continuations,
        now,
        app_state_compaction_policy(),
        runtime_continuation_compaction_policy(),
    );
    existing_continuations.value = merged.continuations;
    Ok((merged.state, existing_continuations))
}

fn merge_runtime_profile_scores_for_save(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
    desired_scores: &BTreeMap<String, RuntimeProfileHealth>,
) -> Result<RecoveredVersionedLoad<BTreeMap<String, RuntimeProfileHealth>>> {
    let mut loaded = load_versioned_runtime_profile_scores(paths, profiles)?;
    loaded.value = merge_runtime_profile_scores(&loaded.value, desired_scores, profiles);
    Ok(loaded)
}

fn merge_runtime_backoffs_for_save(
    paths: &AppPaths,
    profiles: &BTreeMap<String, ProfileEntry>,
    desired_backoffs: &RuntimeProfileBackoffs,
) -> Result<RecoveredVersionedLoad<RuntimeProfileBackoffs>> {
    let mut loaded = load_versioned_runtime_profile_backoffs(paths, profiles)?;
    loaded.value = merge_runtime_profile_backoffs(
        &loaded.value,
        desired_backoffs,
        profiles,
        Local::now().timestamp(),
    );
    Ok(loaded)
}

fn persist_runtime_state_snapshot_save(
    paths: &AppPaths,
    prepared: &PreparedRuntimeStateSnapshotSave,
) -> Result<()> {
    // Continuations are restored as the stronger source of truth on startup,
    // so persist them before the state snapshot to reduce crash windows where
    // a newer state file could be overwritten by an older continuation sidecar.
    save_runtime_continuations_at_generation(
        paths,
        &prepared.continuations.value,
        &prepared.state.profiles,
        prepared.continuations.generation,
    )?;
    write_state_json_atomic(paths, &prepared.json)?;
    save_runtime_profile_scores_at_generation(
        paths,
        &prepared.profile_scores.value,
        &prepared.state.profiles,
        prepared.profile_scores.generation,
    )?;
    persist_runtime_usage_snapshot_save(paths, &prepared.usage_snapshots)?;
    save_runtime_profile_backoffs_at_generation(
        paths,
        &prepared.backoffs.value,
        &prepared.state.profiles,
        prepared.backoffs.generation,
    )
}

fn persist_runtime_state_selected_snapshot_save(
    paths: &AppPaths,
    prepared: &PreparedRuntimeStateSelectedSnapshotSave,
) -> Result<()> {
    if let Some(continuations) = prepared.continuations.as_ref() {
        save_runtime_continuations_at_generation(
            paths,
            &continuations.value,
            &prepared.profiles,
            continuations.generation,
        )?;
    }
    if let Some(json) = prepared.json.as_ref() {
        write_state_json_atomic(paths, json)?;
    }
    if let Some(profile_scores) = prepared.profile_scores.as_ref() {
        save_runtime_profile_scores_at_generation(
            paths,
            &profile_scores.value,
            &prepared.profiles,
            profile_scores.generation,
        )?;
    }
    if let Some(usage_snapshots) = prepared.usage_snapshots.as_ref() {
        persist_runtime_usage_snapshot_save(paths, usage_snapshots)?;
    }
    if let Some(backoffs) = prepared.backoffs.as_ref() {
        save_runtime_profile_backoffs_at_generation(
            paths,
            &backoffs.value,
            &prepared.profiles,
            backoffs.generation,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod local_resume_tests {
    use super::{
        AppState, BTreeMap, ProfileRegistry, ResponseProfileBinding, RuntimeContinuationStore,
        prepare_runtime_snapshot_state, rewrite_unavailable_profile_bindings,
    };
    #[test]
    fn local_resume_snapshot_keeps_profileless_identity_but_not_deleted_named_profiles() {
        let identity =
            prodex_provider_core::RuntimeProviderBindingIdentity::from_public_credential_identity(
                prodex_provider_core::ProviderId::OpenAi,
                "prodex-local",
                "http://127.0.0.1:8080/v1",
                None,
            )
            .unwrap();
        let binding = ResponseProfileBinding {
            profile_name: "local".into(),
            bound_at: 1,
            binding_identity: Some(identity),
        };
        let registry = ProfileRegistry {
            profiles: BTreeMap::new(),
            registrations: BTreeMap::new(),
        };
        let mut state = AppState::default();
        state
            .session_profile_bindings
            .insert("session-fixture".into(), binding.clone());
        prepare_runtime_snapshot_state(&mut state, &registry, None);
        assert_eq!(state.session_profile_bindings["session-fixture"], binding);
        let mut store = RuntimeContinuationStore::default();
        store
            .session_profile_bindings
            .insert("session-fixture".into(), binding.clone());
        rewrite_unavailable_profile_bindings(&mut store, &BTreeMap::new());
        assert_eq!(store.session_profile_bindings["session-fixture"], binding);
        for name in ["removed-profile", "local"] {
            let mut removed = binding.clone();
            removed.profile_name = name.into();
            removed.binding_identity =
                prodex_provider_core::RuntimeProviderBindingIdentity::from_profile(
                    prodex_provider_core::ProviderId::OpenAi,
                    name,
                    "https://example.com/v1",
                );
            state
                .session_profile_bindings
                .insert("removed".into(), removed.clone());
            store
                .session_profile_bindings
                .insert("removed".into(), removed);
            prepare_runtime_snapshot_state(&mut state, &registry, None);
            rewrite_unavailable_profile_bindings(&mut store, &BTreeMap::new());
            assert!(prodex_state::is_hard_binding_conflict_profile(
                &state.session_profile_bindings["removed"].profile_name
            ));
            assert!(prodex_state::is_hard_binding_conflict_profile(
                &store.session_profile_bindings["removed"].profile_name
            ));
        }
    }
}
