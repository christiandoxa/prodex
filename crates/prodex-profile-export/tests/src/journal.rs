use super::*;

#[test]
fn profile_import_lifecycle_order_keeps_the_first_mutation_for_each_name() {
    let names = ["重复", "alpha", "重复", "beta", "alpha"];

    assert_eq!(
        profile_import_lifecycle_order(&names).unwrap(),
        ProfileImportLifecycleOrder {
            operation_indices: vec![1, 4, 3, 0, 2],
            profile_indices: vec![1, 3, 0],
        }
    );
}

#[test]
fn profile_import_lifecycle_order_rejects_excessive_or_empty_names() {
    let max_operations = PROFILE_EXPORT_MAX_PROFILES * 3;
    let mut names = vec!["test-profile"; max_operations];
    let order = profile_import_lifecycle_order(&names).unwrap();
    assert_eq!(
        order.operation_indices,
        (0..max_operations).collect::<Vec<_>>()
    );
    assert_eq!(order.profile_indices, vec![0]);

    names.push("");
    assert_eq!(
        profile_import_lifecycle_order(&names),
        Err(ProfileImportOrderError::TooManyOperations)
    );
    assert_eq!(
        profile_import_lifecycle_order(&["test-profile", ""]),
        Err(ProfileImportOrderError::EmptyName)
    );
}

#[test]
fn import_auth_update_journal_sort_preserves_recovery_tie_breaks() {
    let older = "2026-01-01T00:00:00Z";
    let newer = "2026-01-02T00:00:00Z";
    let mut journals = [
        ("older", "b.json", older),
        ("first", "b.json", newer),
        ("second", "b.json", newer),
        ("lower-path", "a.json", newer),
    ]
    .map(|(name, path, timestamp)| {
        (
            PathBuf::from(path),
            ImportedExistingProfileAuthUpdateJournal::new(
                name.into(),
                "/home/test-user/test-profile".into(),
                None,
                None,
                timestamp.into(),
            ),
        )
    });

    sort_profile_import_auth_journals(&mut journals).unwrap();

    assert_eq!(
        journals.map(|(_, journal)| journal.profile_name),
        ["second", "first", "lower-path", "older"]
    );
}

#[test]
fn import_auth_update_journal_constructor_sets_current_version() {
    let journal = ImportedExistingProfileAuthUpdateJournal::new(
        "main".to_string(),
        "/tmp/main".to_string(),
        Some("old@example.com".to_string()),
        Some("{}".to_string()),
        "2026-05-02T00:00:00+00:00".to_string(),
    );
    assert_eq!(journal.version, IMPORT_AUTH_UPDATE_JOURNAL_VERSION);
    validate_import_auth_update_journal_version(journal.version).unwrap();
    assert!(validate_import_auth_update_journal_version(journal.version + 1).is_err());
}

#[test]
fn import_auth_update_journal_reader_parses_current_version() {
    let root = profile_export_private_temp_dir("journal-read");
    let path = root.join("main.json");
    let journal = ImportedExistingProfileAuthUpdateJournal::new(
        "main".to_string(),
        "/tmp/main".to_string(),
        Some("old@example.com".to_string()),
        Some("{}".to_string()),
        "2026-05-02T00:00:00+00:00".to_string(),
    );
    write_profile_import_auth_update_journal(&path, &journal).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert_eq!(
        read_profile_import_auth_update_journal(&path).unwrap(),
        journal
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn import_auth_update_journal_writer_rejects_malformed_filenames() {
    let root = profile_export_private_temp_dir("journal-write-name");
    let journal = ImportedExistingProfileAuthUpdateJournal::new(
        "main".into(),
        "/home/test-user/main".into(),
        None,
        None,
        "2026-01-01T00:00:00Z".into(),
    );
    for (filename, message) in [
        (
            "main.txt",
            "auth update journal filename must end with .json",
        ),
        (
            ".json",
            "auth update journal contains an unsafe filename component",
        ),
    ] {
        let path = root.join(filename);
        let error = write_profile_import_auth_update_journal(&path, &journal).unwrap_err();
        assert_eq!(error.to_string(), message);
        assert!(!path.exists());
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn import_auth_update_journal_reader_keeps_legacy_auth_rollback_semantics() {
    let root = profile_export_private_temp_dir("journal-legacy");
    let path = root.join("main.json");
    secret_store::write_private_file_atomic(
        &path,
        br#"{"version":1,"profile_name":"main","codex_home":"/home/test-user/main","previous_email":null,"previous_auth_json":null,"created_at":"2026-05-02T00:00:00+00:00"}"#,
    )
    .unwrap();

    let journal = read_profile_import_auth_update_journal(&path).unwrap();

    assert!(journal.restore_auth_json);
    assert!(journal.previous_provider_json.is_none());
    assert!(journal.previous_secret_files.is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn import_auth_update_journal_reader_rejects_oversized_file() {
    let root = profile_export_private_temp_dir("journal-oversized");
    let path = root.join("main.json");
    secret_store::write_private_file_atomic(&path, b"").unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(1024 * 1024 + 1)
        .unwrap();
    let error = read_profile_import_auth_update_journal(&path).unwrap_err();
    assert!(format!("{error:#}").contains("exceeds safe size limit"));
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn import_auth_update_journal_reader_rejects_symlink() {
    let root = profile_export_private_temp_dir("journal-read-symlink");
    let target = root.join("target.json");
    let path = root.join("main.json");
    std::fs::write(&target, "{}").unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert!(
        read_profile_import_auth_update_journal(&path)
            .unwrap_err()
            .to_string()
            .contains("is not a regular file")
    );
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn import_auth_update_journal_paths_ignore_symlinks() {
    let root = profile_export_private_temp_dir("journal-symlink");
    let journal_root = ensure_profile_import_auth_update_journal_root(&root).unwrap();
    let real_journal = journal_root.join("main-real.json");
    let linked_journal = root.join("linked.json");
    std::fs::write(&real_journal, "{}").unwrap();
    std::fs::write(&linked_journal, "{}").unwrap();
    std::os::unix::fs::symlink(&linked_journal, journal_root.join("main-linked.json")).unwrap();
    assert_eq!(
        profile_import_auth_update_journal_paths(&root).unwrap(),
        vec![real_journal]
    );
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn import_auth_update_journal_root_rejects_symlink() {
    let root = profile_export_private_temp_dir("journal-root-symlink");
    let outside = root.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, profile_import_auth_update_journal_root(&root)).unwrap();
    let list_error = profile_import_auth_update_journal_paths(&root).unwrap_err();
    assert!(list_error.to_string().contains("is a symlink"));
    let ensure_error = ensure_profile_import_auth_update_journal_root(&root).unwrap_err();
    assert!(ensure_error.to_string().contains("is a symlink"));
    assert!(std::fs::read_dir(&outside).unwrap().next().is_none());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn profile_lifecycle_journal_round_trips_and_cleans_up() {
    let root = profile_export_private_temp_dir("lifecycle-journal");
    let path = unique_profile_lifecycle_journal_path(&root, "login", "test-token").unwrap();
    let journal = ProfileLifecycleJournal::new(
        "login".to_string(),
        serde_json::json!({"profile": "main"}),
        "2026-05-02T00:00:00+00:00".to_string(),
    );

    write_profile_lifecycle_journal(&path, &journal).unwrap();
    assert_eq!(read_profile_lifecycle_journal(&path).unwrap(), journal);
    assert_eq!(
        profile_lifecycle_journal_paths(&root).unwrap(),
        vec![path.clone()]
    );

    cleanup_profile_lifecycle_journal(&path);
    assert!(!path.exists());
    assert!(profile_lifecycle_journal_paths(&root).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn profile_lifecycle_journal_boundaries_reject_unknown_values() {
    let root = profile_export_private_temp_dir("lifecycle-boundaries");
    assert!(unique_profile_lifecycle_journal_path(&root, "unknown", "token").is_err());
    assert!(unique_profile_lifecycle_journal_path(&root, "manage", "token").is_ok());
    assert!(unique_profile_lifecycle_journal_path(&root, "login", "../token").is_err());
    assert!(unique_profile_import_auth_update_journal_path(&root, "../profile", "token").is_err());

    let path = unique_profile_lifecycle_journal_path(&root, "login", "token").unwrap();
    let journal = ProfileLifecycleJournal::new(
        "unknown".to_string(),
        serde_json::Value::Null,
        "2026-05-02T00:00:00+00:00".to_string(),
    );
    assert!(write_profile_lifecycle_journal(&path, &journal).is_err());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn journal_path_errors_preserve_suffix_operation_and_component_precedence() {
    for (name, message) in [
        (
            "login-.JSON",
            "profile lifecycle journal filename must end with .json",
        ),
        (
            "login.json",
            "profile lifecycle journal filename is missing its token",
        ),
        ("é-.json", "unknown profile lifecycle operation 'é'"),
        (
            "login-é.json",
            "profile lifecycle journal token contains an unsafe filename component",
        ),
        (
            "private/../login-token.json",
            "journal path contains a parent traversal component",
        ),
    ] {
        assert_eq!(
            validate_profile_lifecycle_journal_path(name)
                .unwrap_err()
                .to_string(),
            message
        );
    }
    assert!(validate_profile_lifecycle_journal_path("manage-token-with-dashes.json").is_ok());
    assert_eq!(
        validate_profile_import_auth_update_journal_path(".json")
            .unwrap_err()
            .to_string(),
        "auth update journal contains an unsafe filename component"
    );
}

#[test]
fn oversized_journal_names_fail_before_creating_the_root() {
    let containing_dir = profile_export_private_temp_dir("large-journal-name");
    let root = containing_dir.join("untouched");
    let oversized = "a".repeat(1024 * 1024 + 1);
    let error = unique_profile_lifecycle_journal_path(&root, "login", &oversized).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("exceeds safe filename size limit")
    );
    assert!(!root.exists());
    std::fs::remove_dir_all(containing_dir).unwrap();
}

#[test]
fn auth_update_journal_debug_redacts_temporary_home() {
    let mut journal = ImportedExistingProfileAuthUpdateJournal::new(
        "main".to_string(),
        "/home/test-user/main".to_string(),
        None,
        None,
        "2026-05-02T00:00:00+00:00".to_string(),
    );
    journal.temporary_home = Some("/home/test-user/.login-secret-sentinel".to_string());

    let debug = format!("{journal:?}");
    assert!(!debug.contains("secret-sentinel"));
    assert!(debug.contains("\"<redacted>\""));
}
