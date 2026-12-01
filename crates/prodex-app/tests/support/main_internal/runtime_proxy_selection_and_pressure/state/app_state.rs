use super::*;

#[test]
fn app_state_profile_registrations_survive_recovery_and_change_on_recreation() {
    let _env = TestEnvVarGuard::lock();
    let temp_dir = TestDir::new();
    let paths = RuntimeProxyFixtureBuilder::new()
        .build_runtime(&temp_dir)
        .paths;
    let mut state = AppState::default();
    for name in ["legacy", "main"] {
        state.profiles.insert(
            name.to_owned(),
            ProfileEntry {
                codex_home: paths.managed_profiles_root.join(name),
                managed: true,
                email: None,
                provider: ProfileProvider::Openai,
            },
        );
    }
    let main = state.profiles.remove("main").unwrap();
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(&paths.state_file, serde_json::to_vec(&state).unwrap()).unwrap();
    state.profiles.insert("main".to_owned(), main);
    state.save(&paths).unwrap();
    let original = load_app_state_registry_read_only(&paths).unwrap().unwrap();
    assert_eq!(original.profiles, state.profiles);
    assert!(original.registrations.contains_key("main"));
    assert!(!original.registrations.contains_key("legacy"));

    state.active_profile = Some("legacy".to_owned());
    state.save(&paths).unwrap();
    fs::write(&paths.state_file, b"{broken").unwrap();
    let backup = load_app_state_registry_read_only(&paths).unwrap().unwrap();
    assert_eq!(backup.registrations, original.registrations);
    assert_eq!(fs::read(&paths.state_file).unwrap(), b"{broken");
    let repaired = load_app_state_with_registration_recovery(&paths).unwrap();
    assert!(repaired.recovered_from_backup);
    assert_eq!(
        repaired.value,
        (state.clone(), original.registrations.clone())
    );

    state
        .save_with_removed_profiles(&paths, &["main".to_owned()])
        .unwrap();
    let removed = load_app_state_registry_read_only(&paths).unwrap().unwrap();
    assert!(!removed.profiles.contains_key("main"));
    assert!(removed.registrations.is_empty());

    state.save(&paths).unwrap();
    let recreated = load_app_state_registry_read_only(&paths).unwrap().unwrap();
    assert_eq!(recreated.profiles, original.profiles);
    assert_ne!(
        recreated.registrations["main"],
        original.registrations["main"]
    );
    assert!(recreated.registration_changed("main", &original.registrations));
    assert!(!recreated.registration_changed("legacy", &original.registrations));
}

#[test]
fn runtime_continuation_journal_reads_backup_profiles_without_repairing_state() {
    let _env = TestEnvVarGuard::lock();
    let temp_dir = TestDir::new();
    let paths = RuntimeProxyFixtureBuilder::new()
        .build_runtime(&temp_dir)
        .paths;
    let state = AppState {
        profiles: BTreeMap::from([(
            "main".to_owned(),
            ProfileEntry {
                codex_home: paths.managed_profiles_root.join("main"),
                managed: true,
                email: None,
                provider: ProfileProvider::Openai,
            },
        )]),
        ..AppState::default()
    };
    state.save(&paths).unwrap();
    let corrupt = b"{broken";
    fs::write(&paths.state_file, corrupt).unwrap();

    let state_lock = acquire_state_file_lock(&paths).unwrap();
    let (finished, completion) = std::sync::mpsc::channel();
    let worker_paths = paths.clone();
    let worker = thread::spawn(move || {
        let now = Local::now().timestamp();
        let incoming = RuntimeContinuationStore {
            response_profile_bindings: BTreeMap::from([(
                "resp-backup".to_owned(),
                ResponseProfileBinding {
                    binding_identity: None,
                    profile_name: "main".to_owned(),
                    bound_at: now,
                },
            )]),
            ..RuntimeContinuationStore::default()
        };
        finished
            .send(save_runtime_continuation_journal_for_profiles(
                &worker_paths,
                &incoming,
                &BTreeMap::new(),
                now,
            ))
            .unwrap();
    });
    let completed = completion.recv_timeout(ci_timing_upper_bound_ms(5_000, 30_000));
    let primary_while_locked = fs::read(&paths.state_file);
    drop(state_lock);
    worker.join().unwrap();
    completed
        .expect("journal save should finish while the state lock is held")
        .unwrap();
    assert_eq!(primary_while_locked.unwrap(), corrupt);

    let journal = load_runtime_continuation_journal_with_recovery(&paths, &state.profiles).unwrap();
    assert_eq!(
        journal.value.continuations.response_profile_bindings["resp-backup"].profile_name,
        "main"
    );
    let repaired = AppState::load_with_recovery(&paths).unwrap();
    assert!(repaired.recovered_from_backup);
    assert_eq!(repaired.value, state);
    assert_eq!(
        fs::read(&paths.state_file).unwrap(),
        fs::read(state_last_good_file_path(&paths)).unwrap()
    );
}

#[test]
fn app_state_save_merges_existing_runtime_bindings() {
    let temp_dir = TestDir::isolated();
    let now = Local::now().timestamp();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let existing = AppState {
        active_profile: Some("main".to_string()),
        profiles: BTreeMap::from([
            (
                "main".to_string(),
                ProfileEntry {
                    codex_home: temp_dir.path.join("homes/main"),
                    managed: true,
                    email: Some("main@example.com".to_string()),
                    provider: ProfileProvider::Openai,
                },
            ),
            (
                "second".to_string(),
                ProfileEntry {
                    codex_home: temp_dir.path.join("homes/second"),
                    managed: true,
                    email: Some("second@example.com".to_string()),
                    provider: ProfileProvider::Openai,
                },
            ),
        ]),
        last_run_selected_at: BTreeMap::from([("main".to_string(), now - 20)]),
        response_profile_bindings: BTreeMap::from([(
            "resp-existing".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: now - 20,
            },
        )]),
        session_profile_bindings: BTreeMap::from([(
            "sess-existing".to_string(),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: now - 20,
            },
        )]),
    };
    existing
        .save(&paths)
        .expect("initial state save should succeed");

    let desired = AppState {
        active_profile: Some("second".to_string()),
        profiles: existing.profiles.clone(),
        last_run_selected_at: BTreeMap::from([("second".to_string(), now - 10)]),
        response_profile_bindings: BTreeMap::new(),
        session_profile_bindings: BTreeMap::new(),
    };
    desired
        .save(&paths)
        .expect("merged state save should succeed");
    existing
        .save(&paths)
        .expect("stale state save should preserve the newer activation");

    let loaded = AppState::load(&paths).expect("state should reload");
    assert_eq!(loaded.active_profile.as_deref(), Some("second"));
    assert_eq!(
        loaded
            .response_profile_bindings
            .get("resp-existing")
            .map(|binding| binding.profile_name.as_str()),
        Some("main")
    );
    assert_eq!(
        loaded
            .session_profile_bindings
            .get("sess-existing")
            .map(|binding| binding.profile_name.as_str()),
        Some("main")
    );
    assert_eq!(
        loaded.last_run_selected_at.get("main").copied(),
        Some(now - 20)
    );
    assert_eq!(
        loaded.last_run_selected_at.get("second").copied(),
        Some(now - 10)
    );
}

#[test]
fn app_state_housekeeping_prunes_stale_entries_on_save() {
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    let now = Local::now().timestamp();
    let stale_last_run = now - APP_STATE_LAST_RUN_RETENTION_SECONDS - 5;
    let stale_response_binding = now - 365 * 24 * 60 * 60;
    let stale_session_binding = now - APP_STATE_SESSION_BINDING_RETENTION_SECONDS - 5;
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
        last_run_selected_at: BTreeMap::from([
            ("main".to_string(), now),
            ("ghost".to_string(), stale_last_run),
        ]),
        response_profile_bindings: BTreeMap::from([
            (
                "resp-fresh".to_string(),
                ResponseProfileBinding {
                    binding_identity: None,
                    profile_name: "main".to_string(),
                    bound_at: now,
                },
            ),
            (
                "resp-stale".to_string(),
                ResponseProfileBinding {
                    binding_identity: None,
                    profile_name: "main".to_string(),
                    bound_at: stale_response_binding,
                },
            ),
        ]),
        session_profile_bindings: BTreeMap::from([
            (
                "sess-fresh".to_string(),
                ResponseProfileBinding {
                    binding_identity: None,
                    profile_name: "main".to_string(),
                    bound_at: now,
                },
            ),
            (
                "sess-stale".to_string(),
                ResponseProfileBinding {
                    binding_identity: None,
                    profile_name: "main".to_string(),
                    bound_at: stale_session_binding,
                },
            ),
        ]),
    };
    state.save(&paths).expect("state should save");

    let loaded = AppState::load(&paths).expect("state should reload");
    let raw = fs::read_to_string(&paths.state_file).expect("state file should be readable");
    assert!(loaded.last_run_selected_at.contains_key("main"));
    assert!(!loaded.last_run_selected_at.contains_key("ghost"));
    assert!(loaded.response_profile_bindings.contains_key("resp-fresh"));
    assert!(loaded.response_profile_bindings.contains_key("resp-stale"));
    assert!(loaded.session_profile_bindings.contains_key("sess-fresh"));
    assert!(!loaded.session_profile_bindings.contains_key("sess-stale"));
    assert!(raw.contains("resp-fresh"));
    assert!(raw.contains("resp-stale"));
    assert!(!raw.contains("sess-stale"));
}

#[test]
fn app_state_load_compacts_in_memory_and_repair_persists_compaction() {
    let temp_dir = TestDir::isolated();
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared"),
        legacy_shared_codex_root: temp_dir.path.join("prodex/shared"),
    };
    fs::create_dir_all(
        paths
            .state_file
            .parent()
            .expect("state file should have a parent"),
    )
    .expect("state dir should exist");
    let now = Local::now().timestamp();
    let stale_last_run = now - APP_STATE_LAST_RUN_RETENTION_SECONDS - 5;
    let stale_session_binding = now - APP_STATE_SESSION_BINDING_RETENTION_SECONDS - 5;
    let stale_response_binding = now - 365 * 24 * 60 * 60;
    let raw = serde_json::json!({
        "active_profile": "main",
        "profiles": {
            "main": {
                "codex_home": temp_dir.path.join("homes/main"),
                "managed": true,
                "email": "main@example.com"
            }
        },
        "profile_registrations": {
            "main": "test-registration"
        },
        "last_run_selected_at": {
            "main": now,
            "ghost": stale_last_run
        },
        "response_profile_bindings": {
            "resp-stale": {
                "profile_name": "main",
                "bound_at": stale_response_binding
            }
        },
        "session_profile_bindings": {
            "sess-stale": {
                "profile_name": "main",
                "bound_at": stale_session_binding
            }
        }
    });
    let raw_bytes = serde_json::to_vec_pretty(&raw).unwrap();
    fs::write(&paths.state_file, &raw_bytes).unwrap();

    let loaded = AppState::load(&paths).expect("state should load");
    assert_eq!(loaded.active_profile.as_deref(), Some("main"));
    assert!(loaded.last_run_selected_at.contains_key("main"));
    assert!(!loaded.last_run_selected_at.contains_key("ghost"));
    assert!(loaded.response_profile_bindings.contains_key("resp-stale"));
    assert!(loaded.session_profile_bindings.is_empty());
    assert_eq!(fs::read(&paths.state_file).unwrap(), raw_bytes);

    let repaired = crate::app_state::load_registered_app_state_and_repair(&paths).unwrap();
    assert_eq!(repaired.state, loaded);
    assert_eq!(repaired.registrations["main"], "test-registration");
    let repaired_bytes = fs::read(&paths.state_file).unwrap();
    assert_eq!(
        serde_json::from_slice::<AppState>(&repaired_bytes).unwrap(),
        loaded
    );
    assert_eq!(
        fs::read(state_last_good_file_path(&paths)).unwrap(),
        repaired_bytes
    );
    let registry = load_app_state_registry_read_only(&paths).unwrap().unwrap();
    assert_eq!(registry.registrations, repaired.registrations);
}

#[test]
fn app_state_response_bindings_are_not_pruned_just_for_size() {
    let temp_dir = TestDir::isolated();
    let now = Local::now().timestamp();
    let mut response_profile_bindings = BTreeMap::new();
    for index in 0..(RESPONSE_PROFILE_BINDING_LIMIT + 3) {
        response_profile_bindings.insert(
            format!("resp-{index:06}-{}", "x".repeat(64)),
            ResponseProfileBinding {
                binding_identity: None,
                profile_name: "main".to_string(),
                bound_at: now + index as i64,
            },
        );
    }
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
        response_profile_bindings,
        session_profile_bindings: BTreeMap::new(),
    };

    let compacted = compact_app_state(state, now);
    assert_eq!(
        compacted.response_profile_bindings.len(),
        RESPONSE_PROFILE_BINDING_LIMIT + 3
    );
    assert!(compacted.response_profile_bindings.contains_key(&format!(
        "resp-{:06}-{}",
        0,
        "x".repeat(64)
    )));
}
