use super::*;

#[test]
fn opened_file_identity_matches_only_its_named_path() {
    let root = env::temp_dir().join(format!(
        "prodex-core-file-identity-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let first = root.join("first");
    let second = root.join("second");
    fs::write(&first, b"first").unwrap();
    fs::write(&second, b"second").unwrap();
    let metadata = fs::symlink_metadata(&first).unwrap();
    let opened = fs::File::open(&first).unwrap();
    let replaced = fs::File::open(&second).unwrap();

    assert!(opened_file_matches_path(&metadata, &first, &opened).unwrap());
    assert!(!opened_file_matches_path(&metadata, &second, &replaced).unwrap());
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn no_follow_open_rejects_a_symlink() {
    let root = env::temp_dir().join(format!(
        "prodex-core-no-follow-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let target = root.join("target");
    let link = root.join("link");
    fs::write(&target, b"secret").unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();

    assert!(open_regular_file_no_follow(&link).is_err());

    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn no_follow_open_rejects_a_fifo_without_waiting_for_a_writer() {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::OpenOptionsExt;
    use std::time::Duration;

    let root = env::temp_dir().join(format!(
        "prodex-core-no-follow-fifo-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let fifo = root.join("pipe");
    let c_fifo = CString::new(fifo.as_os_str().as_bytes()).unwrap();
    // SAFETY: the path is a valid NUL-terminated string and the directory exists.
    assert_eq!(unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) }, 0);
    let reader_guard = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&fifo)
        .unwrap();

    let (send, receive) = std::sync::mpsc::channel();
    let worker_path = fifo.clone();
    let worker = std::thread::spawn(move || {
        let _ = send.send(open_regular_file_no_follow(&worker_path).is_err());
    });
    let completed_without_writer = receive.recv_timeout(Duration::from_secs(1));
    let finished_without_writer = completed_without_writer.is_ok();
    // Release the old blocking open while keeping the FIFO fixture alive.
    let writer_guard = if finished_without_writer {
        None
    } else {
        Some(
            fs::OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&fifo)
                .unwrap(),
        )
    };
    let rejected_fifo = completed_without_writer
        .ok()
        .or_else(|| receive.recv_timeout(Duration::from_secs(1)).ok());
    if rejected_fifo.is_some() {
        worker.join().unwrap();
    } else {
        drop(worker);
    }
    drop(writer_guard);
    drop(reader_guard);
    let _ = fs::remove_dir_all(&root);

    assert!(
        finished_without_writer,
        "FIFO open must not wait for a writer"
    );
    assert_eq!(rejected_fifo, Some(true));
}

#[test]
fn binary_resolution_uses_explicit_path_list() {
    let root = env::temp_dir().join(format!(
        "prodex-core-binary-resolution-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let name = if cfg!(windows) {
        "prodex-test.exe"
    } else {
        "prodex-test"
    };
    let expected = root.join(name);
    fs::write(&expected, b"test").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        fs::set_permissions(&expected, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = env::join_paths([&root]).unwrap();

    assert_eq!(
        resolve_binary_path_in_path(&OsString::from("prodex-test"), Some(&path)),
        Some(fs::canonicalize(&expected).unwrap())
    );

    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn binary_resolution_rejects_non_executable_regular_file() {
    let root = env::temp_dir().join(format!(
        "prodex-core-binary-resolution-no-exec-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let candidate = root.join("prodex-test");
    fs::write(&candidate, b"test").unwrap();
    {
        use std::os::unix::fs::PermissionsExt as _;

        fs::set_permissions(&candidate, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let path = env::join_paths([&root]).unwrap();

    assert_eq!(
        resolve_binary_path_in_path(&OsString::from("prodex-test"), Some(&path)),
        None
    );

    let _ = fs::remove_dir_all(root);
}

#[test]
fn root_temp_file_pid_parses_atomic_write_names() {
    assert_eq!(
        root_temp_file_pid("runtime-backoffs.json.999999999.1.0.tmp"),
        Some(999_999_999)
    );
    assert_eq!(root_temp_file_pid("runtime-backoffs.json.tmp"), None);
}

#[test]
fn unique_root_temp_file_path_matches_owned_temp_policy() {
    let sequence = AtomicU64::new(41);
    let target = Path::new("/home/test-user/.prodex/state.json");
    let temp = unique_root_temp_file_path(target, "fallback.json", &sequence);
    let name = temp.file_name().and_then(|value| value.to_str()).unwrap();

    assert_eq!(temp.parent(), target.parent());
    assert!(name.starts_with("state.json."));
    assert!(name.ends_with(".tmp"));
    assert!(owned_root_temp_file_name(name));
    assert_eq!(root_temp_file_pid(name), Some(std::process::id()));
    assert_eq!(sequence.load(Ordering::Relaxed), 42);
}

#[test]
fn stale_root_temp_file_selection_respects_live_pid() {
    assert!(owned_root_temp_file_name(
        "runtime-backoffs.json.999999999.1.0.tmp"
    ));
    assert!(should_remove_stale_root_temp_file(
        "runtime-backoffs.json.999999999.1.0.tmp",
        100,
        50,
        false,
    ));
    assert!(!should_remove_stale_root_temp_file(
        "runtime-backoffs.json.999999999.1.0.tmp",
        100,
        50,
        true,
    ));
}

#[test]
fn runtime_log_selection_removes_oldest_excess_first() {
    let selected = select_runtime_log_paths_to_remove(
        vec![
            (PathBuf::from("new.log"), 30),
            (PathBuf::from("old.log"), 10),
            (PathBuf::from("middle.log"), 20),
        ],
        15,
        2,
    );
    assert_eq!(selected, vec![PathBuf::from("old.log")]);
}

#[test]
fn path_root_checks_normalize_missing_dot_dot_segments() {
    let root = Path::new("/tmp/prodex/profiles");

    assert!(path_is_strictly_under_root(
        root,
        Path::new("/tmp/prodex/profiles/main")
    ));
    assert!(!path_is_strictly_under_root(
        root,
        Path::new("/tmp/prodex/profiles/../outside")
    ));
    assert!(!path_is_under_root(
        root,
        Path::new("/tmp/prodex/profiles/../../profiles-escape")
    ));
}

#[cfg(unix)]
#[test]
fn path_root_checks_resolve_existing_symlink_parent_for_missing_child() {
    let root = env::temp_dir().join(format!(
        "prodex-core-path-root-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let profiles = root.join("profiles");
    let outside = root.join("outside");
    let link = profiles.join("link");
    let candidate = link.join("main");

    fs::create_dir_all(&profiles).expect("profiles root should exist");
    fs::create_dir_all(&outside).expect("outside target should exist");
    std::os::unix::fs::symlink(&outside, &link).expect("symlink parent should exist");

    assert!(!path_is_under_root(&profiles, &candidate));
    assert!(!path_is_strictly_under_root(&profiles, &candidate));

    let _ = fs::remove_dir_all(root);
}

#[test]
fn runtime_broker_artifact_key_parses_registry_and_lease_names() {
    assert_eq!(
        runtime_broker_artifact_key("runtime-broker-main.json", false),
        Some("main")
    );
    assert_eq!(
        runtime_broker_artifact_key("runtime-broker-main.json.last-good", false),
        Some("main")
    );
    assert_eq!(
        runtime_broker_artifact_key("runtime-broker-main.capability", false),
        Some("main")
    );
    assert_eq!(
        runtime_broker_artifact_key("runtime-broker-main-leases", true),
        Some("main")
    );
    assert_eq!(
        runtime_broker_artifact_key("runtime-broker-main-leases", false),
        None
    );
}

#[test]
fn newest_runtime_log_path_uses_unsigned_timestamp_and_encoded_path() {
    let huge = (u64::MAX as u128) + 123;
    assert_eq!(select_newest_modified_path(Vec::new()), None);
    assert_eq!(
        select_newest_modified_path(vec![
            (huge, PathBuf::from("a.log")),
            (huge - 1, PathBuf::from("too-old.log")),
            (huge, PathBuf::from("雪.log")),
            (huge, PathBuf::from("é.log")),
            (huge, PathBuf::from("z.log")),
        ]),
        Some(PathBuf::from("雪.log")),
        "highest unsigned timestamp, then largest lexical path",
    );
    assert_eq!(
        select_newest_modified_path(vec![
            (1, PathBuf::from("same.log")),
            (1, PathBuf::from("same.log")),
            (1, PathBuf::from("same.log")),
        ]),
        Some(PathBuf::from("same.log")),
    );
    assert_eq!(
        select_newest_modified_path(vec![
            (u128::MAX, PathBuf::from("high")),
            (0, PathBuf::from("lowest")),
            (u128::MAX - 1, PathBuf::from("almost")),
        ]),
        Some(PathBuf::from("high")),
    );
    assert_eq!(
        select_newest_modified_path(vec![(1, PathBuf::from("a/b")), (1, PathBuf::from("a/./z")),]),
        Some(PathBuf::from("a/b")),
    );
}

#[test]
fn newest_runtime_log_path_accepts_more_than_65536_candidates() {
    let mut paths = (0..65_537)
        .map(|index| (index as u128, PathBuf::from(format!("run-{index:05}.log"))))
        .collect::<Vec<_>>();
    paths[0] = (u128::MAX, PathBuf::from("same-top.log"));
    paths[65_536] = (u128::MAX, PathBuf::from("same-top.log"));
    assert_eq!(
        select_newest_modified_path(paths),
        Some(PathBuf::from("same-top.log")),
        "the final input wins a complete timestamp and path tie",
    );
    let mut paths = (0..65_537)
        .map(|index| (1_u128, PathBuf::from(format!("run-{index:05}.log"))))
        .collect::<Vec<_>>();
    paths[0] = (u128::MAX, PathBuf::from("a.log"));
    paths[65_536] = (u128::MAX, PathBuf::from("z.log"));
    assert_eq!(
        select_newest_modified_path(paths),
        Some(PathBuf::from("z.log"))
    );
}

#[test]
fn lexical_file_key_order_preserves_raw_names_and_first_duplicates() {
    let keys = [b"z".as_slice(), b"a", b"a", b"", &[255, 254]];
    assert_eq!(lexical_file_key_order(&keys, false), [3, 1, 2, 0, 4]);
    assert_eq!(lexical_file_key_order(&keys, true), [3, 1, 0, 4]);
}
