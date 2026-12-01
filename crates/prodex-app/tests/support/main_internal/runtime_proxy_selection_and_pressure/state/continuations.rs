use super::*;

#[test]
fn runtime_continuations_first_write_is_fenced_after_missing_read() {
    let _env = TestEnvVarGuard::lock();
    let temp_dir = TestDir::new();
    let (paths, profiles) = first_write_fence_fixture(&temp_dir);
    let path = runtime_continuations_file_path(&paths);
    let backup = runtime_continuations_last_good_file_path(&paths);
    let observed = load_versioned_runtime_continuations(&paths, &profiles).unwrap();
    assert_eq!(observed.generation, 0);
    assert_eq!(observed.value, RuntimeContinuationStore::default());

    let (local, external) = first_write_fence_stores(Local::now().timestamp());
    write_versioned_runtime_sidecar(&path, &backup, 1, &external);
    let error =
        save_runtime_continuations_at_generation(&paths, &local, &profiles, observed.generation)
            .expect_err("a concurrent first write must invalidate the empty merge base");
    assert!(runtime_sidecar_generation_error_is_stale(&error));

    let durable =
        read_versioned_json_file_with_backup::<RuntimeContinuationStore>(&path, &backup).unwrap();
    assert_eq!(durable.generation, 1);
    assert_eq!(durable.value, external);
}

#[test]
fn runtime_continuations_update_retries_on_fresh_data() {
    let _env = TestEnvVarGuard::lock();
    let temp_dir = TestDir::new();
    let (paths, profiles) = first_write_fence_fixture(&temp_dir);
    let path = runtime_continuations_file_path(&paths);
    let backup = runtime_continuations_last_good_file_path(&paths);
    let (initial, external) = first_write_fence_stores(Local::now().timestamp());
    let mut competing = initial.clone();
    competing
        .response_profile_bindings
        .extend(external.response_profile_bindings.clone());
    write_versioned_runtime_sidecar(&path, &backup, 1, &initial);

    update_existing_runtime_continuations(&paths, &profiles, |continuations| {
        continuations.response_profile_bindings.remove("resp-local");
        if !continuations
            .response_profile_bindings
            .contains_key("resp-external")
        {
            write_versioned_runtime_sidecar(&path, &backup, 2, &competing);
        }
    })
    .expect("continuation update should retry after the competing save");

    let durable =
        read_versioned_json_file_with_backup::<RuntimeContinuationStore>(&path, &backup).unwrap();
    assert_eq!(durable.generation, 3);
    assert_eq!(durable.value, external);
}

#[test]
fn runtime_continuation_journal_first_save_merges_concurrent_creation() {
    let _env = TestEnvVarGuard::lock();
    let temp_dir = TestDir::new();
    let (paths, profiles) = first_write_fence_fixture(&temp_dir);
    let path = runtime_continuation_journal_file_path(&paths);
    let backup = runtime_continuation_journal_last_good_file_path(&paths);

    let now = Local::now().timestamp();
    let (local, external) = first_write_fence_stores(now);
    let mut expected = external.response_profile_bindings.clone();
    expected.extend(local.response_profile_bindings.clone());
    let external = RuntimeContinuationJournal {
        saved_at: now,
        continuations: external,
    };
    let competing_path = path.clone();
    let competing_backup = backup.clone();
    BEFORE_CONTINUATION_JOURNAL_WRITE.set(Some(Box::new(move || {
        write_versioned_runtime_sidecar(&competing_path, &competing_backup, 1, &external);
    })));

    save_runtime_continuation_journal_for_profiles(&paths, &local, &profiles, now).unwrap();
    let durable =
        read_versioned_json_file_with_backup::<RuntimeContinuationJournal>(&path, &backup).unwrap();
    assert_eq!(durable.generation, 2);
    assert_eq!(
        durable.value.continuations.response_profile_bindings,
        expected
    );
}

#[path = "continuations/journal_removal.rs"]
mod journal_removal;

fn first_write_fence_fixture(temp_dir: &TestDir) -> (AppPaths, BTreeMap<String, ProfileEntry>) {
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let profiles = BTreeMap::from([(
        "main".to_owned(),
        ProfileEntry {
            codex_home: paths.managed_profiles_root.join("main"),
            managed: true,
            email: None,
            provider: ProfileProvider::Openai,
        },
    )]);
    (paths, profiles)
}

fn first_write_fence_stores(now: i64) -> (RuntimeContinuationStore, RuntimeContinuationStore) {
    let store = |response_id: &str| RuntimeContinuationStore {
        response_profile_bindings: BTreeMap::from([(
            response_id.to_owned(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_owned(),
                bound_at: now,
            },
        )]),
        ..RuntimeContinuationStore::default()
    };
    (store("resp-local"), store("resp-external"))
}

#[test]
fn runtime_continuations_load_legacy_last_good_backup_when_primary_is_invalid() {
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let profiles = BTreeMap::from([(
        "main".to_string(),
        ProfileEntry {
            codex_home: temp_dir.path.join("homes/main"),
            managed: true,
            email: Some("main@example.com".to_string()),
            provider: ProfileProvider::Openai,
        },
    )]);
    let backup_store = RuntimeContinuationStore {
        response_profile_bindings: BTreeMap::from([(
            "resp-legacy".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: Local::now().timestamp(),
            },
        )]),
        ..RuntimeContinuationStore::default()
    };
    fs::create_dir_all(&paths.root).expect("prodex root should exist");
    fs::write(
        runtime_continuations_last_good_file_path(&paths),
        serde_json::to_string_pretty(&backup_store)
            .expect("legacy continuation backup should serialize"),
    )
    .expect("legacy continuation backup should write");
    fs::write(runtime_continuations_file_path(&paths), "{ not valid json")
        .expect("broken continuation primary should write");

    let loaded = load_runtime_continuations_with_recovery(&paths, &profiles)
        .expect("legacy continuation backup recovery should succeed");

    assert!(loaded.recovered_from_backup);
    assert_eq!(
        loaded
            .value
            .response_profile_bindings
            .get("resp-legacy")
            .map(|binding| binding.profile_name.as_str()),
        Some("main")
    );
}

#[test]
fn runtime_continuations_reject_stale_generation_overwrite() {
    let temp_dir = TestDir::isolated();
    let _env = TestEnvVarGuard::lock();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let profiles = BTreeMap::from([(
        "main".to_string(),
        ProfileEntry {
            codex_home: temp_dir.path.join("homes/main"),
            managed: true,
            email: Some("main@example.com".to_string()),
            provider: ProfileProvider::Openai,
        },
    )]);
    let initial_store = RuntimeContinuationStore {
        response_profile_bindings: BTreeMap::from([(
            "resp-old".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: Local::now().timestamp() - 10,
            },
        )]),
        ..RuntimeContinuationStore::default()
    };
    save_runtime_continuations_for_profiles(&paths, &initial_store, &profiles)
        .expect("initial continuation save should succeed");

    let observed = load_versioned_runtime_continuations(&paths, &profiles)
        .expect("initial continuation snapshot should load");
    assert_eq!(observed.generation, 1);
    assert_eq!(observed.value, initial_store);

    let path = runtime_continuations_file_path(&paths);
    let backup = runtime_continuations_last_good_file_path(&paths);
    let newer_store = RuntimeContinuationStore {
        response_profile_bindings: BTreeMap::from([(
            "resp-new".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: Local::now().timestamp(),
            },
        )]),
        ..RuntimeContinuationStore::default()
    };
    write_versioned_runtime_sidecar(&path, &backup, 2, &newer_store);
    assert_eq!(
        load_runtime_continuations_with_recovery(&paths, &profiles)
            .expect("newer continuation snapshot should load")
            .value,
        newer_store
    );

    let stale_store = RuntimeContinuationStore {
        response_profile_bindings: BTreeMap::from([(
            "resp-stale".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: Local::now().timestamp() - 20,
            },
        )]),
        ..RuntimeContinuationStore::default()
    };
    let err = save_runtime_continuations_at_generation(
        &paths,
        &stale_store,
        &profiles,
        observed.generation,
    )
    .expect_err("a later read must not let a stale continuation save overwrite newer state");
    assert!(
        runtime_sidecar_generation_error_is_stale(&err),
        "unexpected stale-save error: {err:#}"
    );

    let durable = read_versioned_json_file_with_backup::<RuntimeContinuationStore>(&path, &backup)
        .expect("newer continuation snapshot should remain readable");
    assert_eq!(durable.generation, 2);
    assert_eq!(durable.value, newer_store);
}

#[test]
fn runtime_state_snapshot_save_retries_stale_continuation_generation() {
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let now = Local::now().timestamp();
    let profiles = BTreeMap::from([(
        "main".to_string(),
        ProfileEntry {
            codex_home: temp_dir.path.join("homes/main"),
            managed: true,
            email: Some("main@example.com".to_string()),
            provider: ProfileProvider::Openai,
        },
    )]);
    let initial_state = AppState {
        active_profile: Some("main".to_string()),
        profiles: profiles.clone(),
        last_run_selected_at: BTreeMap::new(),
        response_profile_bindings: BTreeMap::new(),
        session_profile_bindings: BTreeMap::new(),
    };
    initial_state
        .save(&paths)
        .expect("initial state save should succeed");

    let initial_store = RuntimeContinuationStore {
        response_profile_bindings: BTreeMap::from([(
            "resp-initial".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: now - 30,
            },
        )]),
        ..RuntimeContinuationStore::default()
    };
    save_runtime_continuations_for_profiles(&paths, &initial_store, &profiles)
        .expect("initial continuation save should succeed");

    let external_store = RuntimeContinuationStore {
        response_profile_bindings: BTreeMap::from([(
            "resp-external".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: now - 10,
            },
        )]),
        ..RuntimeContinuationStore::default()
    };
    write_versioned_runtime_sidecar(
        &runtime_continuations_file_path(&paths),
        &runtime_continuations_last_good_file_path(&paths),
        2,
        &external_store,
    );

    let snapshot = AppState {
        active_profile: Some("main".to_string()),
        profiles: profiles.clone(),
        last_run_selected_at: BTreeMap::from([("main".to_string(), now)]),
        response_profile_bindings: BTreeMap::from([(
            "resp-local".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: now,
            },
        )]),
        session_profile_bindings: BTreeMap::new(),
    };
    let revision = AtomicU64::new(1);
    assert!(
        save_runtime_state_snapshot_if_latest(RuntimeStateSnapshotSaveInput {
            paths: &paths,
            snapshot: &snapshot,
            observed_profile_registrations: None,
            continuations: &runtime_continuation_store_from_app_state(&snapshot),
            profile_scores: &BTreeMap::new(),
            usage_snapshots: &BTreeMap::new(),
            backoffs: &RuntimeProfileBackoffs::default(),
            revision: 1,
            latest_revision: &revision,
        })
        .expect("state snapshot save should succeed after stale retry")
    );

    let loaded = load_runtime_continuations_with_recovery(&paths, &profiles)
        .expect("continuations should reload")
        .value;
    assert_eq!(
        loaded
            .response_profile_bindings
            .get("resp-local")
            .map(|binding| binding.profile_name.as_str()),
        Some("main")
    );
    let wrapped: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(runtime_continuations_file_path(&paths))
            .expect("continuation primary should be readable"),
    )
    .expect("continuation primary should remain valid json");
    assert_eq!(wrapped["generation"].as_u64(), Some(3));
}

#[test]
fn runtime_state_snapshot_retry_does_not_resurrect_released_response_binding() {
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let now = Local::now().timestamp();
    let profiles = BTreeMap::from([(
        "main".to_string(),
        ProfileEntry {
            codex_home: temp_dir.path.join("homes/main"),
            managed: true,
            email: Some("main@example.com".to_string()),
            provider: ProfileProvider::Openai,
        },
    )]);
    let initial_state = AppState {
        active_profile: Some("main".to_string()),
        profiles: profiles.clone(),
        last_run_selected_at: BTreeMap::new(),
        response_profile_bindings: BTreeMap::new(),
        session_profile_bindings: BTreeMap::new(),
    };
    initial_state
        .save(&paths)
        .expect("initial state save should succeed");

    let initial_store = RuntimeContinuationStore {
        response_profile_bindings: BTreeMap::from([(
            "resp-stale".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: now - 30,
            },
        )]),
        ..RuntimeContinuationStore::default()
    };
    save_runtime_continuations_for_profiles(&paths, &initial_store, &profiles)
        .expect("initial continuation save should succeed");

    let released_store = RuntimeContinuationStore {
        statuses: RuntimeContinuationStatuses {
            response: BTreeMap::from([("resp-stale".to_string(), dead_continuation_status(now))]),
            ..RuntimeContinuationStatuses::default()
        },
        ..RuntimeContinuationStore::default()
    };
    write_versioned_runtime_sidecar(
        &runtime_continuations_file_path(&paths),
        &runtime_continuations_last_good_file_path(&paths),
        2,
        &released_store,
    );

    let snapshot = AppState {
        active_profile: Some("main".to_string()),
        profiles: profiles.clone(),
        last_run_selected_at: BTreeMap::from([("main".to_string(), now)]),
        response_profile_bindings: BTreeMap::from([(
            "resp-stale".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: now - 10,
            },
        )]),
        session_profile_bindings: BTreeMap::new(),
    };
    let revision = AtomicU64::new(1);
    assert!(
        save_runtime_state_snapshot_if_latest(RuntimeStateSnapshotSaveInput {
            paths: &paths,
            snapshot: &snapshot,
            observed_profile_registrations: None,
            continuations: &runtime_continuation_store_from_app_state(&snapshot),
            profile_scores: &BTreeMap::new(),
            usage_snapshots: &BTreeMap::new(),
            backoffs: &RuntimeProfileBackoffs::default(),
            revision: 1,
            latest_revision: &revision,
        })
        .expect("state snapshot save should succeed after stale retry")
    );

    let loaded = load_runtime_continuations_with_recovery(&paths, &profiles)
        .expect("continuations should reload")
        .value;
    assert!(
        !loaded.response_profile_bindings.contains_key("resp-stale"),
        "released response binding must not be resurrected"
    );
    assert_eq!(
        loaded
            .statuses
            .response
            .get("resp-stale")
            .map(|status| status.state),
        Some(RuntimeContinuationBindingLifecycle::Dead)
    );

    let state = AppState::load(&paths).expect("state should reload");
    assert!(
        !state.response_profile_bindings.contains_key("resp-stale"),
        "state snapshot must not rewrite the released response binding"
    );
}

#[test]
fn runtime_continuation_journal_preserves_concurrent_session_release() {
    let _env = TestEnvVarGuard::lock();
    let temp_dir = TestDir::new();
    let (paths, profiles) = first_write_fence_fixture(&temp_dir);
    let now = Local::now().timestamp();
    let session_id = "released-session";
    let initial = RuntimeContinuationStore {
        session_id_bindings: BTreeMap::from([(
            session_id.to_owned(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_owned(),
                bound_at: now - 30,
            },
        )]),
        ..RuntimeContinuationStore::default()
    };
    save_runtime_continuation_journal_for_profiles(&paths, &initial, &profiles, now - 30)
        .expect("initial journal save should succeed");

    let mut release = RuntimeContinuationStore::default();
    runtime_mark_continuation_status_dead(
        &mut release.statuses,
        RuntimeContinuationBindingKind::SessionId,
        session_id,
        now,
    );
    let competing_paths = paths.clone();
    let competing_profiles = profiles.clone();
    BEFORE_CONTINUATION_JOURNAL_WRITE.set(Some(Box::new(move || {
        save_runtime_continuation_journal_for_profiles(
            &competing_paths,
            &release,
            &competing_profiles,
            now,
        )
        .expect("concurrent release should save first");
    })));

    let (incoming, _) = first_write_fence_stores(now);
    save_runtime_continuation_journal_for_profiles(&paths, &incoming, &profiles, now)
        .expect("journal save should merge the concurrent release");

    let durable = read_versioned_json_file_with_backup::<RuntimeContinuationJournal>(
        &runtime_continuation_journal_file_path(&paths),
        &runtime_continuation_journal_last_good_file_path(&paths),
    )
    .expect("journal should reload");
    assert_eq!(durable.generation, 3);
    assert_eq!(durable.value.saved_at, now);
    let saved = durable.value.continuations;
    assert_eq!(
        saved.response_profile_bindings,
        incoming.response_profile_bindings
    );
    assert_eq!(
        saved.statuses.session_release_epochs.get(session_id),
        Some(&now),
        "the merge must preserve the concurrent session release"
    );
    assert!(!saved.session_id_bindings.contains_key(session_id));
}

#[test]
fn runtime_continuation_journal_save_for_profiles_preserves_bindings_without_state_file() {
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let now = Local::now().timestamp();
    let profiles = BTreeMap::from([(
        "main".to_string(),
        ProfileEntry {
            codex_home: temp_dir.path.join("homes/main"),
            managed: true,
            email: Some("main@example.com".to_string()),
            provider: ProfileProvider::Openai,
        },
    )]);
    let continuations = RuntimeContinuationStore {
        response_profile_bindings: BTreeMap::from([(
            "resp-main".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: now,
            },
        )]),
        ..RuntimeContinuationStore::default()
    };

    save_runtime_continuation_journal_for_profiles(&paths, &continuations, &profiles, now)
        .expect("journal save with explicit profiles should succeed");

    let loaded = load_runtime_continuation_journal_with_recovery(&paths, &profiles)
        .expect("journal should reload")
        .value;
    assert_eq!(loaded.saved_at, now);
    assert_eq!(
        loaded
            .continuations
            .response_profile_bindings
            .get("resp-main")
            .map(|binding| binding.profile_name.as_str()),
        Some("main")
    );
}

#[test]
fn runtime_continuation_journal_does_not_resurrect_released_response_binding() {
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let now = Local::now().timestamp();
    let state = AppState {
        active_profile: Some("main".to_string()),
        profiles: BTreeMap::from([(
            "main".to_string(),
            ProfileEntry {
                codex_home: temp_dir.path.join("homes/main"),
                managed: true,
                email: Some("main@example.com".to_string()),
                provider: ProfileProvider::Openai,
            },
        )]),
        last_run_selected_at: BTreeMap::new(),
        response_profile_bindings: BTreeMap::new(),
        session_profile_bindings: BTreeMap::new(),
    };
    state.save(&paths).expect("state should save");

    let initial = RuntimeContinuationStore {
        response_profile_bindings: BTreeMap::from([(
            "resp-stale".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: now - 30,
            },
        )]),
        ..RuntimeContinuationStore::default()
    };
    save_runtime_continuation_journal(&paths, &initial, now - 30)
        .expect("initial journal save should succeed");

    let external = RuntimeContinuationJournal {
        saved_at: now - 5,
        continuations: RuntimeContinuationStore {
            statuses: RuntimeContinuationStatuses {
                response: BTreeMap::from([(
                    "resp-stale".to_string(),
                    dead_continuation_status(now),
                )]),
                ..RuntimeContinuationStatuses::default()
            },
            ..RuntimeContinuationStore::default()
        },
    };
    write_versioned_runtime_sidecar(
        &runtime_continuation_journal_file_path(&paths),
        &runtime_continuation_journal_last_good_file_path(&paths),
        2,
        &external,
    );

    let incoming = RuntimeContinuationStore {
        response_profile_bindings: BTreeMap::from([(
            "resp-stale".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: now - 10,
            },
        )]),
        ..RuntimeContinuationStore::default()
    };
    save_runtime_continuation_journal(&paths, &incoming, now)
        .expect("journal save should preserve the released response status");

    let loaded = load_runtime_continuation_journal_with_recovery(&paths, &state.profiles)
        .expect("journal should reload")
        .value;
    assert_eq!(loaded.saved_at, now);
    assert!(
        !loaded
            .continuations
            .response_profile_bindings
            .contains_key("resp-stale"),
        "released response binding must not be resurrected in the journal"
    );
    assert_eq!(
        loaded
            .continuations
            .statuses
            .response
            .get("resp-stale")
            .map(|status| status.state),
        Some(RuntimeContinuationBindingLifecycle::Dead)
    );
}
