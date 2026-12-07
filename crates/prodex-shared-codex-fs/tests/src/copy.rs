use super::*;
use chrono::{Datelike, Utc};
use filetime::FileTime;
use std::time::{SystemTime, UNIX_EPOCH};

struct CopyTestDir {
    path: PathBuf,
}

impl CopyTestDir {
    fn new(name: &str) -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after epoch")
            .as_nanos();
        let path = env::temp_dir().join(format!(
            "prodex-shared-copy-{name}-{}-{unique}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("test dir should be created");
        Self { path }
    }
}

impl Drop for CopyTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn copy_codex_home_rejects_a_destination_inside_the_source() {
    let temp_dir = CopyTestDir::new("nested-destination");
    let source = temp_dir.path.join("source");
    let packages = source.join("packages");
    let destination = packages.join("copy");
    fs::create_dir(&source).expect("source should be created");

    copy_codex_home(&source, &destination).expect_err("a copy must stay outside the source tree");
    copy_directory_contents(&source, &destination)
        .expect_err("a directory merge must stay outside the source tree");

    assert!(
        !packages.exists(),
        "the copy must leave the source untouched"
    );
}

fn make_readonly(path: &Path) {
    let mut permissions = fs::metadata(path)
        .expect("metadata should read")
        .permissions();
    permissions.set_readonly(true);
    fs::set_permissions(path, permissions).expect("permissions should update");
}

#[test]
fn copy_directory_contents_replaces_readonly_existing_file() {
    let temp_dir = CopyTestDir::new("readonly-existing-file");
    let source = temp_dir.path.join("source");
    let destination = temp_dir.path.join("destination");
    let relative_pack_path = Path::new(".tmp/plugins/.git/objects/pack/pack-test.pack");
    let source_pack_path = source.join(relative_pack_path);
    let destination_pack_path = destination.join(relative_pack_path);

    fs::create_dir_all(source_pack_path.parent().expect("source parent"))
        .expect("source parent should be created");
    fs::create_dir_all(destination_pack_path.parent().expect("destination parent"))
        .expect("destination parent should be created");
    fs::write(&source_pack_path, "fresh plugin pack").expect("source pack should write");
    fs::write(&destination_pack_path, "stale plugin pack").expect("destination pack should write");
    make_readonly(&destination_pack_path);

    copy_directory_contents(&source, &destination)
        .expect("readonly destination pack should be replaced");

    assert_eq!(
        fs::read_to_string(&destination_pack_path).expect("destination pack should be readable"),
        "fresh plugin pack"
    );
}

#[test]
fn copy_directory_contents_preserves_source_file_modified_time() {
    let temp_dir = CopyTestDir::new("preserve-mtime");
    let source = temp_dir.path.join("source");
    let destination = temp_dir.path.join("destination");
    let source_file = source.join("sessions/2026/06/19/session.jsonl");
    let destination_file = destination.join("sessions/2026/06/19/session.jsonl");
    let source_mtime = FileTime::from_unix_time(1_765_930_560, 123_000_000);

    fs::create_dir_all(source_file.parent().expect("source parent"))
        .expect("source parent should be created");
    fs::write(&source_file, "session").expect("source file should write");
    fs::set_times(
        &source_file,
        fs::FileTimes::new().set_modified(source_mtime.into()),
    )
    .expect("source mtime should update");

    copy_directory_contents(&source, &destination).expect("copy should succeed");

    let destination_mtime = FileTime::from(
        fs::metadata(&destination_file)
            .expect("destination metadata should read")
            .modified()
            .expect("mtime should be readable"),
    );
    assert_eq!(destination_mtime, source_mtime);
}

#[test]
fn copy_directory_entry_ignores_a_source_file_removed_after_enumeration() {
    let temp_dir = CopyTestDir::new("vanished-source-file");
    let source = temp_dir.path.join("source");
    let destination = temp_dir.path.join("destination");
    let source_file = source.join("queue_1.sqlite-journal");
    let destination_file = destination.join("queue_1.sqlite-journal");
    fs::create_dir_all(&source).expect("source should exist");
    fs::write(&source_file, "journal").expect("source file should write");
    let file_type = fs::symlink_metadata(&source_file)
        .expect("source metadata should read")
        .file_type();
    fs::remove_file(&source_file).expect("source should disappear");

    copy_directory_entry(&source, &source_file, &destination_file, file_type)
        .expect("a transient source file may disappear");

    assert!(!destination_file.exists());
}

#[cfg(unix)]
#[test]
fn copy_directory_contents_does_not_preserve_symlink_escape() {
    let temp_dir = CopyTestDir::new("symlink-escape");
    let source = temp_dir.path.join("source");
    let destination = temp_dir.path.join("destination");
    let outside = temp_dir.path.join("outside-secret.txt");
    let source_link = source.join("auth.json");

    fs::create_dir_all(&source).expect("source should exist");
    fs::write(&outside, "outside secret").expect("outside target should write");
    std::os::unix::fs::symlink(&outside, &source_link).expect("source symlink should be created");

    copy_directory_contents(&source, &destination).expect("copy should succeed");

    assert!(
        fs::symlink_metadata(destination.join("auth.json")).is_err(),
        "copy must not preserve symlinks that point outside the copied CODEX_HOME"
    );
}

#[cfg(unix)]
#[test]
fn copy_directory_contents_rejects_destination_directory_symlink_escape() {
    let temp_dir = CopyTestDir::new("destination-symlink-escape");
    let source = temp_dir.path.join("source");
    let destination = temp_dir.path.join("destination");
    let outside = temp_dir.path.join("outside");
    fs::create_dir_all(source.join("nested")).expect("source directory should be created");
    fs::create_dir_all(&destination).expect("destination should be created");
    fs::create_dir_all(&outside).expect("outside directory should be created");
    fs::write(source.join("nested/secret.txt"), "source data").expect("source should write");
    std::os::unix::fs::symlink(&outside, destination.join("nested"))
        .expect("destination symlink should be created");

    copy_directory_contents(&source, &destination)
        .expect_err("copy must not follow a destination directory symlink");

    assert!(
        fs::symlink_metadata(outside.join("secret.txt")).is_err(),
        "copy must not write through a destination symlink"
    );
}

#[cfg(unix)]
#[test]
fn copy_directory_contents_restores_private_mode_on_existing_child_directory() {
    use std::os::unix::fs::PermissionsExt as _;

    let temp_dir = CopyTestDir::new("existing-child-private-mode");
    let source = temp_dir.path.join("source");
    let destination = temp_dir.path.join("destination");
    fs::create_dir_all(source.join("nested")).expect("source child should be created");
    fs::create_dir_all(destination.join("nested")).expect("destination child should be created");
    fs::set_permissions(
        destination.join("nested"),
        fs::Permissions::from_mode(0o775),
    )
    .expect("destination child mode should update");
    fs::write(source.join("nested/session.jsonl"), "session")
        .expect("source file should be written");

    copy_directory_contents(&source, &destination).expect("copy should succeed");

    assert_eq!(
        fs::metadata(destination.join("nested"))
            .expect("destination child metadata should read")
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
}

#[cfg(unix)]
#[test]
fn copy_codex_home_rejects_destination_directory_symlink_escape() {
    let temp_dir = CopyTestDir::new("destination-root-symlink-escape");
    let source = temp_dir.path.join("source");
    let destination = temp_dir.path.join("destination");
    let outside = temp_dir.path.join("outside");
    fs::create_dir_all(&source).expect("source should be created");
    fs::create_dir_all(&outside).expect("outside directory should be created");
    fs::write(source.join("secret.txt"), "source data").expect("source should write");
    std::os::unix::fs::symlink(&outside, &destination)
        .expect("destination symlink should be created");

    copy_codex_home(&source, &destination)
        .expect_err("copy must not follow a destination root symlink");

    assert!(
        fs::symlink_metadata(outside.join("secret.txt")).is_err(),
        "copy must not write through a destination root symlink"
    );
}

#[cfg(unix)]
#[test]
fn copy_codex_home_skips_codex_managed_packages_directory() {
    let temp_dir = CopyTestDir::new("codex-packages");
    let source = temp_dir.path.join("source");
    let destination = temp_dir.path.join("destination");
    let release_dir = source.join("packages/standalone/releases/0.145.0-aarch64-apple-darwin");
    let current_link = source.join("packages/standalone/current");

    fs::create_dir_all(&release_dir).expect("release dir should be created");
    fs::write(release_dir.join("codex"), "binary").expect("release binary should write");
    std::os::unix::fs::symlink(
        Path::new("releases/0.145.0-aarch64-apple-darwin"),
        &current_link,
    )
    .expect("release symlink should be created");
    fs::write(source.join("config.toml"), "model = \"gpt-5\"\n").expect("config should write");

    copy_codex_home(&source, &destination)
        .expect("Codex managed packages directory must not fail the copy");

    assert_eq!(
        fs::read_to_string(destination.join("config.toml")).expect("config should be readable"),
        "model = \"gpt-5\"\n"
    );
    assert!(
        fs::symlink_metadata(destination.join("packages")).is_err(),
        "Codex managed packages directory should not be copied into the profile"
    );
}

#[cfg(unix)]
#[test]
fn copy_codex_home_without_chat_history_skips_history_roots() {
    let temp_dir = CopyTestDir::new("skip-chat-history");
    let source = temp_dir.path.join("source");
    let destination = temp_dir.path.join("destination");
    for relative in [
        "history.jsonl",
        "sessions/2026/08/18/rollout.jsonl",
        "archived_sessions/2026/08/18/rollout.jsonl",
        "attachments/id/pasted.txt",
        "image_attachments/id/image.png",
        "packages/standalone/releases/current/codex",
    ] {
        let path = source.join(relative);
        fs::create_dir_all(path.parent().expect("source parent")).expect("source parent");
        fs::write(path, "chat history").expect("chat history should write");
    }
    fs::write(source.join("config.toml"), "model = \"gpt-5\"\n").expect("config should write");

    copy_codex_home_without_chat_history(&source, &destination)
        .expect("metadata copy should succeed");

    assert_eq!(
        fs::read_to_string(destination.join("config.toml")).expect("config should copy"),
        "model = \"gpt-5\"\n"
    );
    for relative in [
        "history.jsonl",
        "sessions",
        "archived_sessions",
        "attachments",
        "image_attachments",
        "packages",
    ] {
        assert!(
            fs::symlink_metadata(destination.join(relative)).is_err(),
            "chat history root {relative} should be left for the overlay linker"
        );
    }
}

#[cfg(unix)]
#[test]
fn recent_session_maintenance_ignores_large_historical_and_archived_trees() {
    let temp_dir = CopyTestDir::new("recent-maintenance");
    let paths = AppPaths {
        root: temp_dir.path.join("prodex"),
        state_file: temp_dir.path.join("prodex/state.json"),
        managed_profiles_root: temp_dir.path.join("prodex/profiles"),
        shared_codex_root: temp_dir.path.join("shared-codex"),
        legacy_shared_codex_root: temp_dir.path.join("legacy-shared-codex"),
    };
    let today = Utc::now().date_naive();
    let recent_dir = paths.shared_codex_root.join(format!(
        "sessions/{}/{:02}/{:02}",
        today.year(),
        today.month(),
        today.day()
    ));
    fs::create_dir_all(&recent_dir).expect("recent session directory should exist");
    let session_id = "01900000-0000-7000-8000-000000000004";
    let session_file = recent_dir.join(format!("rollout-{session_id}.jsonl"));
    let source = temp_dir.path.join("codex-clipboard-recent.png");
    fs::write(&source, b"recent image").expect("recent source should write");
    fs::write(
        &session_file,
        format!(
            "{{\"timestamp\":\"{}T08:00:00Z\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"{session_id}\",\"session_id\":\"{session_id}\"}}}}\n{{\"text\":\"<image path=\\\"{}\\\">\"}}\n",
            today,
            source.display()
        ),
    )
    .expect("recent session should write");
    for root in [
        paths.shared_codex_root.join("sessions/2000/01/01"),
        paths.shared_codex_root.join("archived_sessions/2000/01/01"),
    ] {
        fs::create_dir_all(&root).expect("historical directory should exist");
        for index in 0..5_000 {
            fs::write(root.join(format!("rollout-{index}.jsonl")), [0xff])
                .expect("historical session should write");
        }
    }

    assert_eq!(
        maintain_recent_managed_codex_sessions(&paths)
            .expect("recent maintenance should not read historical sessions"),
        Some(session_file.clone())
    );
    assert_eq!(
        fs::read(
            paths
                .shared_codex_root
                .join("image_attachments/codex-clipboard-recent.png")
        )
        .expect("recent attachment should persist"),
        b"recent image"
    );
    assert!(
        maintain_recent_managed_codex_sessions(&paths)
            .expect("unchanged recent maintenance should succeed")
            .is_some()
    );
}

#[cfg(unix)]
#[test]
fn copy_codex_home_copies_nested_packages_directory() {
    let temp_dir = CopyTestDir::new("nested-packages");
    let source = temp_dir.path.join("source");
    let destination = temp_dir.path.join("destination");
    let nested_file = source.join("skills/packages/manifest.json");

    fs::create_dir_all(nested_file.parent().expect("nested parent"))
        .expect("nested parent should be created");
    fs::write(&nested_file, "{}").expect("nested file should write");

    copy_codex_home(&source, &destination).expect("copy should succeed");

    assert_eq!(
        fs::read_to_string(destination.join("skills/packages/manifest.json"))
            .expect("nested file should be readable"),
        "{}"
    );
}

#[cfg(unix)]
#[test]
fn copy_codex_home_cleans_only_destination_it_created_after_failure() {
    let temp_dir = CopyTestDir::new("failed-copy-cleanup");
    let source = temp_dir.path.join("source");
    let internal_dir = source.join("state/releases/current");
    let directory_link = source.join("state/current");

    fs::create_dir_all(&internal_dir).expect("internal directory should be created");
    std::os::unix::fs::symlink(&internal_dir, &directory_link)
        .expect("directory symlink should be created");

    for destination_existed in [false, true] {
        let destination = temp_dir
            .path
            .join(format!("destination-{destination_existed}"));
        if destination_existed {
            fs::create_dir(&destination).expect("existing destination should be created");
        }

        copy_codex_home(&source, &destination)
            .expect_err("directory symlink should fail the file-only copy");

        assert_eq!(
            destination.exists(),
            destination_existed,
            "copy should remove only the destination it created"
        );
    }
}

#[cfg(unix)]
#[test]
fn copy_directory_contents_localizes_internal_file_symlink() {
    let temp_dir = CopyTestDir::new("internal-file-symlink");
    let source = temp_dir.path.join("source");
    let destination = temp_dir.path.join("destination");
    let source_file = source.join("AGENTS.base.md");
    let source_link = source.join("AGENTS.md");
    let destination_link = destination.join("AGENTS.md");

    fs::create_dir_all(&source).expect("source should exist");
    fs::write(&source_file, "# Local agents\n").expect("source target should write");
    std::os::unix::fs::symlink(&source_file, &source_link)
        .expect("source symlink should be created");

    copy_directory_contents(&source, &destination).expect("copy should succeed");

    assert_eq!(
        fs::read_to_string(&destination_link).expect("localized symlink file should read"),
        "# Local agents\n"
    );
    assert!(
        !fs::symlink_metadata(&destination_link)
            .expect("destination metadata should read")
            .file_type()
            .is_symlink(),
        "internal file symlink should be localized as a regular file"
    );
}
