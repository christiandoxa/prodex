use super::*;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

struct ImageAttachmentTestDir {
    path: PathBuf,
}

impl ImageAttachmentTestDir {
    fn new(name: &str) -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after epoch")
            .as_nanos();
        let path = env::temp_dir().join(format!(
            "prodex-image-attachments-{name}-{}-{unique}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("test dir should be created");
        Self { path }
    }

    #[cfg(unix)]
    fn app_paths(&self) -> AppPaths {
        AppPaths {
            root: self.path.join("prodex"),
            state_file: self.path.join("prodex/state.json"),
            managed_profiles_root: self.path.join("prodex/profiles"),
            shared_codex_root: self.path.join("shared-codex"),
            legacy_shared_codex_root: self.path.join("legacy-shared-codex"),
        }
    }
}

impl Drop for ImageAttachmentTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn persist_codex_session_image_attachments_rewrites_escaped_session_path() {
    let temp_dir = ImageAttachmentTestDir::new("escaped-session-path");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/10");
    let image_source = temp_dir.path.join("codex-clipboard-test.png");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::write(&image_source, b"png bytes").expect("source image should write");
    fs::write(
        &session_file,
        format!(
            r#"{{"payload":{{"content":[{{"type":"input_text","text":"<image name=[Image #1] path=\"{}\">"}}]}}}}"#,
            image_source.display()
        ),
    )
    .expect("session should write");

    persist_codex_session_image_attachments(&codex_home).expect("image attachments should persist");

    let copied = codex_home
        .join("image_attachments")
        .join("codex-clipboard-test.png");
    assert_eq!(
        fs::read(&copied).expect("copied image should be readable"),
        b"png bytes"
    );
    let rewritten = fs::read_to_string(&session_file).expect("session should be readable");
    assert!(rewritten.contains(&format!(r#"path=\"{}\""#, copied.display())));
    assert!(!rewritten.contains(&image_source.display().to_string()));
}

#[cfg(unix)]
#[test]
fn persist_codex_session_image_attachments_preserves_private_file_mode() {
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = ImageAttachmentTestDir::new("private-file-mode");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/10");
    let image_source = temp_dir.path.join("codex-clipboard-private.png");
    let session_file = sessions_dir.join("rollout.jsonl");
    fs::create_dir_all(&sessions_dir).unwrap();
    fs::write(&image_source, b"png").unwrap();
    fs::write(
        &session_file,
        format!(
            r#"{{"payload":{{"text":"<image path=\"{}\">"}}}}"#,
            image_source.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&session_file, fs::Permissions::from_mode(0o600)).unwrap();

    persist_codex_session_image_attachments(&codex_home).unwrap();

    assert_eq!(
        fs::metadata(&session_file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let stable = codex_home.join("image_attachments/codex-clipboard-private.png");
    let rewritten = fs::read_to_string(&session_file).unwrap();
    assert!(rewritten.contains(&stable.display().to_string()));
    assert!(!rewritten.contains(&image_source.display().to_string()));
}

#[test]
fn persist_codex_session_file_image_attachment_error_redacts_session_path() {
    let temp_dir = ImageAttachmentTestDir::new("session-path-error-redaction");
    let codex_home = temp_dir.path.join("codex-home");
    let session_file = temp_dir.path.join("sessions/secret-profile/rollout.jsonl");

    let error = persist_codex_session_file_image_attachments(&codex_home, &session_file)
        .unwrap_err()
        .to_string();

    assert_eq!(error, "failed to read codex session file");
    assert!(!error.contains("secret-profile"));
    assert!(!error.contains(session_file.to_string_lossy().as_ref()));
}

#[test]
fn persist_codex_session_image_attachments_skips_oversized_session_file() {
    let temp_dir = ImageAttachmentTestDir::new("oversized-session-file");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/10");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::File::create(&session_file)
        .expect("session should be created")
        .set_len(CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES + 1)
        .expect("session size should be set");

    persist_codex_session_image_attachments(&codex_home)
        .expect("oversized session should not block attachment maintenance");

    assert_eq!(
        fs::metadata(&session_file)
            .expect("session metadata should remain readable")
            .len(),
        CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES + 1
    );
}

#[test]
fn persist_codex_session_image_attachments_preserves_source_text_with_image_prefix() {
    let temp_dir = ImageAttachmentTestDir::new("source-image-prefix");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/07/10");
    let session_file = sessions_dir.join("rollout.jsonl");
    let contents = concat!(
        r#"{"timestamp":"2026-07-10T00:00:00Z","type":"session_meta","payload":{"id":"test"}}"#,
        "\n",
        r#"{"type":"response_item","payload":{"text":"const PREFIX: &str = \"<image \"; value > 0;"}}"#,
        "\n"
    );

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::write(&session_file, contents).expect("session should write");

    persist_codex_session_image_attachments(&codex_home).expect("maintenance should succeed");

    assert_eq!(
        fs::read_to_string(&session_file).expect("session should be readable"),
        contents
    );
}

#[test]
fn persist_codex_session_image_attachments_skips_active_session_tree() {
    let temp_dir = ImageAttachmentTestDir::new("active-session-tree");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/07/10");
    let image_source = temp_dir.path.join("codex-clipboard-active.png");
    let stable = codex_home.join("image_attachments/codex-clipboard-active.png");
    let session_file = sessions_dir.join("rollout.jsonl");
    let contents = format!(
        r#"{{"payload":{{"text":"<image path=\"{}\">"}}}}"#,
        image_source.display()
    );

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::write(&image_source, b"active png").expect("source image should write");
    fs::write(&session_file, &contents).expect("session should write");
    let active_lock =
        lock_codex_sessions_for_child(&codex_home).expect("active session lock should succeed");

    persist_codex_session_image_attachments(&codex_home).expect("maintenance should defer");

    assert_eq!(
        fs::read_to_string(&session_file).expect("session should be readable"),
        contents
    );
    assert!(!stable.exists());

    drop(active_lock);
    persist_codex_session_image_attachments(&codex_home).expect("maintenance should run");
    assert_eq!(
        fs::read(&stable).expect("stable image should be readable"),
        b"active png"
    );
}

#[cfg(unix)]
#[test]
fn child_session_lock_times_out_while_repair_holds_exclusive_lock() {
    let temp_dir = ImageAttachmentTestDir::new("bounded-child-lock");
    let codex_home = temp_dir.path.join("codex-home");
    let lock_path = codex_home.join("sessions/.prodex-maintenance.lock");
    fs::create_dir_all(lock_path.parent().expect("lock parent")).expect("lock parent");
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .expect("lock file should open");
    lock.lock().expect("exclusive lock should succeed");

    let started = Instant::now();
    let error = lock_codex_sessions_for_child(&codex_home)
        .expect_err("child lock should not wait indefinitely");

    assert!(started.elapsed() < std::time::Duration::from_secs(4));
    assert!(error.to_string().contains("timed out"));
}

#[test]
fn persist_codex_session_image_attachments_rewrites_to_existing_stable_copy_when_source_is_gone() {
    let temp_dir = ImageAttachmentTestDir::new("clipboard-image-source-gone");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/10");
    let old_path = temp_dir
        .path
        .join("deleted-overlay/codex-clipboard-test.png");
    let stable = codex_home
        .join("image_attachments")
        .join("codex-clipboard-test.png");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::create_dir_all(stable.parent().unwrap()).expect("stable dir should exist");
    fs::write(&stable, b"stable png bytes").expect("stable image should write");
    fs::write(
        &session_file,
        format!(
            r#"{{"payload":{{"content":[{{"type":"input_text","text":"<image path=\"{}\">"}}]}}}}"#,
            old_path.display()
        ),
    )
    .expect("session should write");

    persist_codex_session_image_attachments(&codex_home).expect("image attachments should persist");

    let rewritten = fs::read_to_string(&session_file).expect("session should be readable");
    assert!(
        rewritten.contains(&stable.display().to_string()),
        "session should use existing stable clipboard image: {rewritten}"
    );
    assert!(
        !rewritten.contains(&old_path.display().to_string()),
        "session should not retain deleted clipboard path: {rewritten}"
    );
}

#[cfg(unix)]
#[test]
fn persist_codex_session_image_attachments_replaces_stable_symlink() {
    let temp_dir = ImageAttachmentTestDir::new("clipboard-image-stable-symlink");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/10");
    let image_source = temp_dir.path.join("codex-clipboard-stable-symlink.png");
    let stable = codex_home.join("image_attachments/codex-clipboard-stable-symlink.png");
    let outside_target = temp_dir.path.join("outside-target.png");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::create_dir_all(stable.parent().unwrap()).expect("stable dir should exist");
    fs::write(&image_source, b"safe png bytes").expect("source image should write");
    fs::write(&outside_target, b"outside target").expect("outside target should write");
    std::os::unix::fs::symlink(&outside_target, &stable).expect("stable symlink should be created");
    fs::write(
        &session_file,
        format!(
            r#"{{"payload":{{"content":[{{"type":"input_text","text":"<image path=\"{}\">"}}]}}}}"#,
            image_source.display()
        ),
    )
    .expect("session should write");

    persist_codex_session_image_attachments(&codex_home).expect("attachments should persist");

    assert!(
        fs::symlink_metadata(&stable)
            .expect("stable metadata should exist")
            .file_type()
            .is_file()
    );
    assert_eq!(
        fs::read(&stable).expect("stable image should be readable"),
        b"safe png bytes"
    );
    assert_eq!(
        fs::read(&outside_target).expect("outside target should be readable"),
        b"outside target"
    );
    let rewritten = fs::read_to_string(&session_file).expect("session should be readable");
    assert!(rewritten.contains(&stable.display().to_string()));
    assert!(!rewritten.contains(&image_source.display().to_string()));
}

#[test]
fn persist_codex_session_local_images_array_rewrites_clipboard_path() {
    let temp_dir = ImageAttachmentTestDir::new("local-images-array");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/30");
    let image_source = temp_dir.path.join("codex-clipboard-local-array.png");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::write(&image_source, b"local image bytes").expect("source image should write");
    fs::write(
        &session_file,
        serde_json::json!({
            "type": "event_msg",
            "payload": {
                "type": "user_message",
                "message": "[Image #1]",
                "images": [],
                "local_images": [image_source.as_path()],
                "text_elements": [{ "placeholder": "[Image #1]" }]
            }
        })
        .to_string(),
    )
    .expect("session should write");

    persist_codex_session_image_attachments(&codex_home).expect("image attachments should persist");

    let copied = codex_home
        .join("image_attachments")
        .join("codex-clipboard-local-array.png");
    assert_eq!(
        fs::read(&copied).expect("copied image should be readable"),
        b"local image bytes"
    );
    let rewritten = fs::read_to_string(&session_file).expect("session should be readable");
    let rewritten: serde_json::Value =
        serde_json::from_str(&rewritten).expect("valid session JSON");
    assert_eq!(
        rewritten["payload"]["local_images"][0].as_str(),
        Some(copied.to_string_lossy().as_ref())
    );
}

#[test]
fn persist_codex_session_local_images_array_rewrites_to_existing_stable_copy_when_source_is_gone() {
    let temp_dir = ImageAttachmentTestDir::new("local-images-array-source-gone");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/30");
    let old_path = temp_dir
        .path
        .join("deleted-overlay/codex-clipboard-local-array.png");
    let stable = codex_home
        .join("image_attachments")
        .join("codex-clipboard-local-array.png");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::create_dir_all(stable.parent().unwrap()).expect("stable dir should exist");
    fs::write(&stable, b"stable local image").expect("stable image should write");
    fs::write(
        &session_file,
        format!(
            r#"{{"payload":{{"type":"user_message","local_images":["{}"]}}}}"#,
            old_path.display()
        ),
    )
    .expect("session should write");

    persist_codex_session_image_attachments(&codex_home).expect("image attachments should persist");

    let rewritten = fs::read_to_string(&session_file).expect("session should be readable");
    assert!(rewritten.contains(&stable.display().to_string()));
    assert!(!rewritten.contains(&old_path.display().to_string()));
}

#[test]
fn persist_codex_session_clipboard_image_ignores_non_temp_source() {
    let temp_dir = ImageAttachmentTestDir::new("clipboard-image-non-temp-source");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/30");
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock should be after epoch")
        .as_nanos();
    let outside_root = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .expect("a user home should exist")
        .join(format!(
            "prodex-image-attachments-non-temp-{}-{unique}",
            std::process::id()
        ));
    let image_source = outside_root.join("codex-clipboard-secret.png");
    let session_file = sessions_dir.join("rollout.jsonl");
    let _ = fs::remove_dir_all(&outside_root);

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::create_dir_all(&outside_root).expect("outside dir should be created");
    fs::write(&image_source, b"not a Codex clipboard temp file").expect("source should write");
    fs::write(
        &session_file,
        format!(
            r#"{{"payload":{{"type":"user_message","local_images":["{}"]}}}}"#,
            image_source.display()
        ),
    )
    .expect("session should write");

    persist_codex_session_image_attachments(&codex_home).expect("attachments should persist");

    let copied = codex_home.join("image_attachments/codex-clipboard-secret.png");
    assert!(
        !copied.exists(),
        "non-temp clipboard-like path should not be copied"
    );
    let rewritten = fs::read_to_string(&session_file).expect("session should be readable");
    assert!(rewritten.contains(&image_source.display().to_string()));
    let _ = fs::remove_dir_all(&outside_root);
}

#[cfg(unix)]
#[test]
fn persist_codex_session_attachment_ignores_symlink_source() {
    let temp_dir = ImageAttachmentTestDir::new("attachment-symlink-source");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/24");
    let target = temp_dir.path.join("target-secret.txt");
    let paste_source = temp_dir
        .path
        .join("overlay/attachments/11111111-2222-4333-8444-555555555555/pasted-text-1.txt");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::create_dir_all(paste_source.parent().unwrap()).expect("paste source dir should exist");
    fs::write(&target, b"symlink target should not be copied").expect("target should write");
    std::os::unix::fs::symlink(&target, &paste_source).expect("symlink should be created");
    fs::write(
        &session_file,
        format!(
            r#"{{"type":"response_item","payload":{{"arguments":"{{\"path\":\"{}\"}}"}}}}"#,
            paste_source.display()
        ),
    )
    .expect("session should write");

    persist_codex_session_image_attachments(&codex_home).expect("attachments should persist");

    let copied =
        codex_home.join("attachments/11111111-2222-4333-8444-555555555555/pasted-text-1.txt");
    assert!(
        !copied.exists(),
        "symlink attachment source should not be copied"
    );
    let rewritten = fs::read_to_string(&session_file).expect("session should be readable");
    assert!(rewritten.contains(&paste_source.display().to_string()));
}

#[cfg(unix)]
#[test]
fn persist_codex_session_attachment_replaces_stable_symlink() {
    let temp_dir = ImageAttachmentTestDir::new("attachment-stable-symlink");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/24");
    let paste_source = temp_dir
        .path
        .join("overlay/attachments/11111111-2222-4333-8444-555555555555/pasted-text-1.txt");
    let stable =
        codex_home.join("attachments/11111111-2222-4333-8444-555555555555/pasted-text-1.txt");
    let outside_target = temp_dir.path.join("outside-target.txt");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::create_dir_all(paste_source.parent().unwrap()).expect("paste source dir should exist");
    fs::create_dir_all(stable.parent().unwrap()).expect("stable dir should exist");
    fs::write(&paste_source, b"safe pasted context").expect("paste source should write");
    fs::write(&outside_target, b"outside target").expect("outside target should write");
    std::os::unix::fs::symlink(&outside_target, &stable).expect("stable symlink should be created");
    fs::write(
        &session_file,
        format!(
            r#"{{"type":"response_item","payload":{{"arguments":"{{\"path\":\"{}\"}}"}}}}"#,
            paste_source.display()
        ),
    )
    .expect("session should write");

    persist_codex_session_image_attachments(&codex_home).expect("attachments should persist");

    assert!(
        fs::symlink_metadata(&stable)
            .expect("stable metadata should exist")
            .file_type()
            .is_file()
    );
    assert_eq!(
        fs::read(&stable).expect("stable paste should be readable"),
        b"safe pasted context"
    );
    assert_eq!(
        fs::read(&outside_target).expect("outside target should be readable"),
        b"outside target"
    );
    let rewritten = fs::read_to_string(&session_file).expect("session should be readable");
    assert!(rewritten.contains(&stable.display().to_string()));
    assert!(!rewritten.contains(&paste_source.display().to_string()));
}

#[cfg(unix)]
#[test]
fn prepare_managed_codex_home_persists_session_image_paths_in_shared_root() {
    let temp_dir = ImageAttachmentTestDir::new("prepare-shared-root");
    let paths = temp_dir.app_paths();
    let codex_home = temp_dir.path.join("profile-codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/10");
    let image_source = temp_dir.path.join("codex-clipboard-shared.png");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::write(&image_source, b"shared png").expect("source image should write");
    fs::write(
        &session_file,
        format!(
            r#"{{"payload":{{"content":[{{"type":"input_text","text":"<image name=[Image #2] path=\"{}\">"}}]}}}}"#,
            image_source.display()
        ),
    )
    .expect("session should write");

    prepare_managed_codex_home(&paths, &codex_home).expect("managed home should prepare");

    let copied = paths
        .shared_codex_root
        .join("image_attachments/codex-clipboard-shared.png");
    assert_eq!(
        fs::read(&copied).expect("shared image should be readable"),
        b"shared png"
    );
    let shared_session = paths
        .shared_codex_root
        .join("sessions/2026/06/10/rollout.jsonl");
    let rewritten = fs::read_to_string(shared_session).expect("shared session should be readable");
    assert!(rewritten.contains(&format!(r#"path=\"{}\""#, copied.display())));
    assert_eq!(
        fs::read_link(codex_home.join("sessions")).expect("sessions should be linked"),
        paths.shared_codex_root.join("sessions")
    );
}

#[test]
fn persist_codex_session_pasted_text_paths_in_tool_arguments() {
    let temp_dir = ImageAttachmentTestDir::new("pasted-text-tool-args");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/24");
    let paste_source = temp_dir
        .path
        .join("overlay/attachments/11111111-2222-4333-8444-555555555555/pasted-text-1.txt");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::create_dir_all(paste_source.parent().unwrap()).expect("paste source dir should exist");
    fs::write(&paste_source, b"important pasted context").expect("paste source should write");
    let arguments = serde_json::json!({
        "path": paste_source.as_path(),
        "max_bytes": 12_000
    })
    .to_string();
    fs::write(
        &session_file,
        serde_json::json!({
            "type": "response_item",
            "payload": { "arguments": arguments }
        })
        .to_string(),
    )
    .expect("session should write");

    persist_codex_session_image_attachments(&codex_home).expect("attachments should persist");

    let copied = codex_home
        .join("attachments")
        .join("11111111-2222-4333-8444-555555555555")
        .join("pasted-text-1.txt");
    assert_eq!(
        fs::read(&copied).expect("copied paste should be readable"),
        b"important pasted context"
    );
    let rewritten = fs::read_to_string(&session_file).expect("session should be readable");
    let rewritten: serde_json::Value =
        serde_json::from_str(&rewritten).expect("valid session JSON");
    let arguments: serde_json::Value = serde_json::from_str(
        rewritten["payload"]["arguments"]
            .as_str()
            .expect("tool arguments string"),
    )
    .expect("valid tool arguments JSON");
    assert_eq!(
        arguments["path"].as_str(),
        Some(copied.to_string_lossy().as_ref())
    );
}

#[test]
fn persist_codex_session_attachment_image_paths_in_goal_resume_context() {
    let temp_dir = ImageAttachmentTestDir::new("attachment-image-goal-resume");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/25");
    let image_source = temp_dir
        .path
        .join("overlay/attachments/31e02015-1740-4a23-85fe-51cf33a476e6/image-1.png");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::create_dir_all(image_source.parent().unwrap()).expect("image source dir should exist");
    fs::write(&image_source, b"png attachment bytes").expect("image source should write");
    fs::write(
        &session_file,
        serde_json::json!({
            "type": "event",
            "payload": {
                "content": [{
                    "type": "input_text",
                    "text": format!("resume goal with image file: {}", image_source.display())
                }]
            }
        })
        .to_string(),
    )
    .expect("session should write");

    persist_codex_session_image_attachments(&codex_home).expect("attachments should persist");

    let copied = codex_home
        .join("attachments")
        .join("31e02015-1740-4a23-85fe-51cf33a476e6")
        .join("image-1.png");
    assert_eq!(
        fs::read(&copied).expect("copied image attachment should be readable"),
        b"png attachment bytes"
    );
    let rewritten = fs::read_to_string(&session_file).expect("session should be readable");
    let rewritten: serde_json::Value =
        serde_json::from_str(&rewritten).expect("valid session JSON");
    let text = rewritten["payload"]["content"][0]["text"]
        .as_str()
        .expect("goal text");
    assert!(
        text.contains(&copied.display().to_string()),
        "session should point at stable attachment image path: {text}"
    );
    assert!(
        !text.contains(&image_source.display().to_string()),
        "session should not retain ephemeral overlay image path: {text}"
    );
}

#[test]
fn persist_codex_session_attachment_image_rewrites_to_existing_stable_copy_when_source_is_gone() {
    let temp_dir = ImageAttachmentTestDir::new("attachment-image-source-gone");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/25");
    let old_path = temp_dir
        .path
        .join("deleted-overlay/attachments/31e02015-1740-4a23-85fe-51cf33a476e6/image-1.png");
    let stable = codex_home
        .join("attachments")
        .join("31e02015-1740-4a23-85fe-51cf33a476e6")
        .join("image-1.png");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::create_dir_all(stable.parent().unwrap()).expect("stable dir should exist");
    fs::write(&stable, b"stable image attachment").expect("stable image should write");
    fs::write(
        &session_file,
        format!(
            r#"{{"payload":{{"content":[{{"type":"input_text","text":"Resume goal with image file: {}"}}]}}}}"#,
            old_path.display()
        ),
    )
    .expect("session should write");

    persist_codex_session_image_attachments(&codex_home).expect("attachments should persist");

    let rewritten = fs::read_to_string(&session_file).expect("session should be readable");
    assert!(
        rewritten.contains(&stable.display().to_string()),
        "session should use existing stable image attachment: {rewritten}"
    );
    assert!(
        !rewritten.contains(&old_path.display().to_string()),
        "session should not retain deleted overlay image path: {rewritten}"
    );
}

#[test]
fn attachment_scanner_accepts_mixed_separator_boundaries() {
    for path in [
        r"C:\Users\runner\deleted-overlay/attachments\34d42e43-d282-44e7-8786-74f086b8e151\pasted-text-1.txt",
        r"C:\Users\runner\deleted-overlay\attachments/34d42e43-d282-44e7-8786-74f086b8e151/image-1.png",
        r"/tmp/deleted-overlay/attachments\34d42e43-d282-44e7-8786-74f086b8e151\pasted-text-1.txt",
        r"/tmp/deleted-overlay\attachments/34d42e43-d282-44e7-8786-74f086b8e151/image-1.png",
    ] {
        let contents = format!("attachment: {path}\n");
        let (start, end) = InlinePath::Attachment
            .next(&contents, 0)
            .expect("mixed-separator attachment path should be detected");
        assert_eq!(&contents[start..end], path);
    }
}

#[test]
fn persist_codex_session_attachment_paths_stop_at_escaped_json_newline() {
    let temp_dir = ImageAttachmentTestDir::new("attachment-json-newline");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/09/29");
    let attachment_id = "34d42e43-d282-44e7-8786-74f086b8e151";
    let old_root = temp_dir
        .path
        .join("deleted-overlay/attachments")
        .join(attachment_id);
    let old_text = old_root.join("pasted-text-1.txt");
    let old_image = old_root.join("image-1.png");
    let stable_root = codex_home.join("attachments").join(attachment_id);
    let stable_text = stable_root.join("pasted-text-1.txt");
    let stable_image = stable_root.join("image-1.png");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should exist");
    fs::create_dir_all(&stable_root).expect("stable attachment dir should exist");
    fs::write(&stable_text, b"stable pasted text").expect("stable paste should write");
    fs::write(&stable_image, b"stable image").expect("stable image should write");
    fs::write(
        &session_file,
        serde_json::json!({
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "user",
                "content": [{
                    "type": "input_text",
                    "text": format!(
                        "pasted text file: {}\nimage file: {}",
                        old_text.display(),
                        old_image.display()
                    )
                }]
            }
        })
        .to_string(),
    )
    .expect("session should write");

    persist_codex_session_image_attachments(&codex_home)
        .expect("attachment maintenance should succeed");

    let rewritten = fs::read_to_string(&session_file).expect("session should be readable");
    let value: serde_json::Value =
        serde_json::from_str(&rewritten).expect("rewritten session should remain valid JSON");
    let text = value["payload"]["content"][0]["text"]
        .as_str()
        .expect("input text should remain a string");
    assert!(
        text.contains(stable_text.to_string_lossy().as_ref()),
        "{text}"
    );
    assert!(
        text.contains(stable_image.to_string_lossy().as_ref()),
        "{text}"
    );
    assert!(!text.contains("deleted-overlay"), "{text}");
}

#[path = "image_attachments/scanner_regressions.rs"]
mod scanner_regressions;

#[test]
fn persist_codex_session_pasted_text_rewrites_to_existing_stable_copy_when_source_is_gone() {
    let temp_dir = ImageAttachmentTestDir::new("pasted-text-source-gone");
    let codex_home = temp_dir.path.join("codex-home");
    let sessions_dir = codex_home.join("sessions/2026/06/24");
    let old_path = temp_dir
        .path
        .join("deleted-overlay/attachments/aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee/pasted-text-1.txt");
    let stable = codex_home
        .join("attachments")
        .join("aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee")
        .join("pasted-text-1.txt");
    let session_file = sessions_dir.join("rollout.jsonl");

    fs::create_dir_all(&sessions_dir).expect("sessions dir should be created");
    fs::create_dir_all(stable.parent().unwrap()).expect("stable dir should exist");
    fs::write(&stable, b"stable pasted context").expect("stable paste should write");
    fs::write(
        &session_file,
        format!(
            r#"{{"payload":{{"content":[{{"type":"input_text","text":"Read {} before continuing."}}]}}}}"#,
            old_path.display()
        ),
    )
    .expect("session should write");

    persist_codex_session_image_attachments(&codex_home).expect("attachments should persist");

    let rewritten = fs::read_to_string(&session_file).expect("session should be readable");
    assert!(
        rewritten.contains(&stable.display().to_string()),
        "session should use existing stable copy: {rewritten}"
    );
    assert!(
        !rewritten.contains(&old_path.display().to_string()),
        "session should not retain deleted overlay path: {rewritten}"
    );
}
