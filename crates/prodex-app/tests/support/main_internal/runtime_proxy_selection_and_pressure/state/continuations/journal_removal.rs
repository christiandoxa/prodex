use super::*;

#[test]
fn runtime_continuation_journal_late_writer_cannot_restore_removed_owner() {
    let _env = TestEnvVarGuard::lock();
    let temp_dir = TestDir::new();
    let now = Local::now().timestamp();
    let (paths, profiles, incoming) = journal_last_profile_save_fixture(&temp_dir, now);
    let competing_paths = paths.clone();
    BEFORE_CONTINUATION_JOURNAL_WRITE.set(Some(Box::new(move || {
        remove_last_journal_profile(&competing_paths);
    })));

    save_runtime_continuation_journal_for_profiles(&paths, &incoming, &profiles, now).unwrap();
    let saved = load_runtime_continuation_journal_with_recovery(&paths, &BTreeMap::new())
        .unwrap()
        .value;
    assert!(
        saved
            .continuations
            .response_profile_bindings
            .values()
            .all(|binding| binding.profile_name != "main"),
        "an in-flight writer must not restore a removed named owner"
    );
}

#[test]
fn runtime_continuation_journal_late_writer_cannot_bind_recreated_profile() {
    use crate::app_state::load_app_state_registry_read_only;

    let _env = TestEnvVarGuard::lock();
    let temp_dir = TestDir::new();
    let now = Local::now().timestamp();
    let (paths, profiles, mut incoming) = journal_last_profile_save_fixture(&temp_dir, now);
    let observed = load_app_state_registry_read_only(&paths)
        .unwrap()
        .unwrap()
        .registrations;
    let identity = prodex_provider_core::RuntimeProviderBindingIdentity::from_profile(
        prodex_provider_core::ProviderId::OpenAi,
        "main",
        "https://example.com/v1",
    )
    .unwrap();
    incoming
        .response_profile_bindings
        .get_mut("resp-local")
        .unwrap()
        .binding_identity = Some(identity);

    let replacement = AppState {
        active_profile: Some("main".to_owned()),
        profiles: profiles.clone(),
        ..AppState::default()
    };
    let competing_paths = paths.clone();
    BEFORE_CONTINUATION_JOURNAL_WRITE.set(Some(Box::new(move || {
        remove_last_journal_profile(&competing_paths);
        replacement.save(&competing_paths).unwrap();
    })));

    save_runtime_continuation_journal_with_registrations(
        &paths,
        &incoming,
        &profiles,
        Some(&observed),
        now,
    )
    .unwrap();
    let durable = load_app_state_registry_read_only(&paths).unwrap().unwrap();
    assert_eq!(durable.profiles, profiles);
    let saved = load_runtime_continuation_journal_with_recovery(&paths, &profiles)
        .unwrap()
        .value;
    assert!(
        !saved
            .continuations
            .response_profile_bindings
            .contains_key("resp-local"),
        "a late save must not bind the old response to the recreated profile"
    );

    let binding = incoming
        .response_profile_bindings
        .remove("resp-local")
        .unwrap();
    incoming
        .response_profile_bindings
        .insert("resp-fresh".to_owned(), binding.clone());
    save_runtime_continuation_journal_with_registrations(
        &paths,
        &incoming,
        &profiles,
        Some(&durable.registrations),
        now,
    )
    .unwrap();
    let fresh = load_runtime_continuation_journal_with_recovery(&paths, &profiles)
        .unwrap()
        .value;
    assert_eq!(
        fresh.continuations.response_profile_bindings["resp-fresh"],
        binding
    );
}

#[test]
fn runtime_continuation_journal_preserves_recreated_generation_after_removal() {
    let _env = TestEnvVarGuard::lock();
    let temp_dir = TestDir::new();
    let now = Local::now().timestamp();
    let (paths, profiles, incoming) = journal_last_profile_save_fixture(&temp_dir, now);
    let session_id = "released-session";
    let mut recreated = RuntimeContinuationStore::default();
    runtime_mark_continuation_status_dead(
        &mut recreated.statuses,
        RuntimeContinuationBindingKind::SessionId,
        session_id,
        now,
    );
    let identity =
        prodex_provider_core::RuntimeProviderBindingIdentity::from_public_credential_identity(
            prodex_provider_core::ProviderId::OpenAi,
            "prodex-local",
            "https://example.com/v1",
            None,
        )
        .expect("fixture binding identity should be valid");
    let profileless = ResponseProfileBinding {
        profile_name: "local".to_owned(),
        bound_at: now,
        binding_identity: Some(identity),
    };
    recreated
        .response_profile_bindings
        .insert("resp-profileless".to_owned(), profileless.clone());

    let competing_paths = paths.clone();
    BEFORE_CONTINUATION_JOURNAL_WRITE.set(Some(Box::new(move || {
        remove_last_journal_profile(&competing_paths);
        save_runtime_continuation_journal_for_profiles(
            &competing_paths,
            &recreated,
            &BTreeMap::new(),
            now + 1,
        )
        .expect("competing journal writer should recreate the journal");
        let recreated = read_versioned_json_file_with_backup::<RuntimeContinuationJournal>(
            &runtime_continuation_journal_file_path(&competing_paths),
            &runtime_continuation_journal_last_good_file_path(&competing_paths),
        )
        .unwrap();
        assert_eq!(recreated.generation, 1);
    })));

    save_runtime_continuation_journal_for_profiles(&paths, &incoming, &profiles, now).unwrap();
    let durable = read_versioned_json_file_with_backup::<RuntimeContinuationJournal>(
        &runtime_continuation_journal_file_path(&paths),
        &runtime_continuation_journal_last_good_file_path(&paths),
    )
    .unwrap();
    assert_eq!(durable.generation, 2);
    let saved = durable.value.continuations;
    assert_eq!(
        saved.statuses.session_release_epochs.get(session_id),
        Some(&now),
        "the writer must merge the release from the recreated journal"
    );
    assert_eq!(durable.value.saved_at, now + 1);
    assert_eq!(
        saved.response_profile_bindings["resp-profileless"],
        profileless
    );
    assert!(
        saved
            .response_profile_bindings
            .values()
            .all(|binding| binding.profile_name != "main")
    );
}

#[test]
fn runtime_continuation_journal_session_release_leaves_removed_pair_absent() {
    let _env = TestEnvVarGuard::lock();
    let temp_dir = TestDir::new();
    let now = Local::now().timestamp();
    let (paths, _, _) = journal_last_profile_save_fixture(&temp_dir, now);
    let _prodex_home = TestEnvVarGuard::set("PRODEX_HOME", &paths.root.to_string_lossy());
    let competing_paths = paths.clone();
    BEFORE_CONTINUATION_JOURNAL_WRITE.set(Some(Box::new(move || {
        let report = remove_versioned_json_file_with_backup_under(
            &competing_paths.root,
            &runtime_continuation_journal_file_path(&competing_paths),
            &runtime_continuation_journal_last_good_file_path(&competing_paths),
        )
        .unwrap();
        assert!(report.failures.is_empty());
        assert_eq!(report.removed, 2);
    })));

    crate::app_commands::runtime_launch::clear_codex_session_binding("released-session")
        .expect("session release should complete without creating a journal");
    assert!(!runtime_continuation_journal_file_path(&paths).exists());
    assert!(!runtime_continuation_journal_last_good_file_path(&paths).exists());
}

fn journal_last_profile_save_fixture(
    temp_dir: &TestDir,
    now: i64,
) -> (
    AppPaths,
    BTreeMap<String, ProfileEntry>,
    RuntimeContinuationStore,
) {
    let (paths, profiles) = first_write_fence_fixture(temp_dir);
    AppState {
        active_profile: Some("main".to_owned()),
        profiles: profiles.clone(),
        ..AppState::default()
    }
    .save(&paths)
    .expect("initial profile should save");
    let (incoming, initial) = first_write_fence_stores(now);
    save_runtime_continuation_journal_for_profiles(&paths, &initial, &profiles, now)
        .expect("initial journal should save");
    (paths, profiles, incoming)
}

fn remove_last_journal_profile(paths: &AppPaths) {
    let _prodex_home = TestEnvVarGuard::set("PRODEX_HOME", &paths.root.to_string_lossy());
    handle_remove_profile(RemoveProfileArgs {
        name: None,
        all: true,
        delete_home: false,
    })
    .expect("last profile should be removed");
    assert!(!runtime_continuation_journal_file_path(paths).exists());
    assert!(!runtime_continuation_journal_last_good_file_path(paths).exists());
}
