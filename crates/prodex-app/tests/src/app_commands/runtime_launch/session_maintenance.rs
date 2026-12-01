use super::*;
use chrono::{Datelike, Utc};

#[test]
fn post_exit_maintenance_stabilizes_history_image_attachment_paths() {
    let root = temp_dir("post-exit-history-attachment");
    let _home = TestEnvVarGuard::set("PRODEX_HOME", root.to_str().unwrap());
    let _shared_override = TestEnvVarGuard::set("PRODEX_SHARED_CODEX_HOME", "shared-codex");
    let paths = AppPaths::discover().expect("paths should resolve");
    let today = Utc::now().date_naive();
    let sessions_dir = paths.shared_codex_root.join(format!(
        "sessions/{}/{:02}/{:02}",
        today.year(),
        today.month(),
        today.day()
    ));
    let session_file = sessions_dir.join("rollout.jsonl");
    let image_source = root.join("codex-clipboard-history.png");
    fs::create_dir_all(&root).expect("root dir should exist");
    fs::create_dir_all(&sessions_dir).expect("sessions dir should exist");
    fs::write(&image_source, b"png bytes").expect("source image should write");
    let original_text = format!(
        "pasted session text plus <image path=\"{}\">",
        image_source.display()
    );
    fs::write(
        &session_file,
        format!(
            "{}\n",
            serde_json::json!({
                "timestamp": Utc::now().to_rfc3339(),
                "type": "event",
                "payload": {
                    "content": [{
                        "type": "input_text",
                        "text": original_text,
                    }],
                },
            })
        ),
    )
    .expect("session should write");

    let child = ChildProcessPlan::new(
        std::ffi::OsString::from("codex"),
        paths.shared_codex_root.clone(),
    );
    maintain_shared_codex_sessions_after_child_exit(&child);

    let copied = paths
        .shared_codex_root
        .join("image_attachments/codex-clipboard-history.png");
    assert_eq!(
        fs::read(&copied).expect("stable image should exist"),
        b"png bytes"
    );
    let rewritten = fs::read_to_string(&session_file).expect("session should read");
    let rewritten: serde_json::Value =
        serde_json::from_str(rewritten.trim()).expect("rewritten session should remain valid JSON");
    let rewritten_text = rewritten["payload"]["content"][0]["text"]
        .as_str()
        .expect("rewritten input text should remain present");
    assert!(
        rewritten_text.contains("pasted session text plus"),
        "post-exit maintenance should preserve pasted session text: {rewritten_text}"
    );
    let rewritten_path = rewritten_text
        .split_once("<image path=\"")
        .and_then(|(_, suffix)| suffix.strip_suffix("\">"))
        .expect("rewritten input should keep its image path tag");
    assert_eq!(std::path::Path::new(rewritten_path), copied);
    assert_ne!(std::path::Path::new(rewritten_path), image_source);
}

#[cfg(unix)]
#[test]
fn post_exit_maintenance_preserves_overlay_pastes_for_profile_resume() {
    let temp = crate::test_support::TestTempDir::new("overlay-pasted-attachments");
    let _home = TestEnvVarGuard::set("PRODEX_HOME", &temp.path().to_string_lossy());
    let _shared = TestEnvVarGuard::set("PRODEX_SHARED_CODEX_HOME", "shared-codex");
    let paths = AppPaths::discover().unwrap();
    let first_home = paths.managed_profiles_root.join("first");
    prodex_shared_codex_fs::prepare_managed_codex_home(&paths, &first_home).unwrap();
    let first_overlay = prodex_optional_tools::prepare_prodex_overlay_home(
        &paths.managed_profiles_root,
        &first_home,
    )
    .unwrap();

    let attachment_dir = "attachments/bbbbbbbb-cccc-4ddd-8eee-ffffffffffff";
    let text_file = "pasted-text-1.txt";
    let image_file = "image-1.png";
    let attached_text = |home: &Path| {
        let dir = home.join(attachment_dir);
        format!(
            "Pasted Content: {} and image {}",
            dir.join(text_file).display(),
            dir.join(image_file).display()
        )
    };
    let overlay_attachments = first_overlay.join(attachment_dir);
    fs::create_dir_all(&overlay_attachments).unwrap();
    fs::write(overlay_attachments.join(text_file), b"pasted text").unwrap();
    fs::write(overlay_attachments.join(image_file), b"pasted image").unwrap();

    let session_id = "00000000-0000-7000-8000-000000000042";
    let relative_rollout = "sessions/2026/06/05/rollout-fixture.jsonl";
    let overlay_rollout = first_overlay.join(relative_rollout);
    fs::create_dir_all(overlay_rollout.parent().unwrap()).unwrap();
    let objective = attached_text(&first_overlay);
    fs::write(
        &overlay_rollout,
        format!(
            "{}{}\n",
            session_meta_line(session_id, temp.path(), Some("openai")),
            serde_json::json!({
                "timestamp": "2026-06-05T01:00:01Z",
                "type": "response_item",
                "payload": {"text": &objective},
            })
        ),
    )
    .unwrap();

    let goals_db = paths.shared_codex_root.join("goals_1.sqlite");
    let db = rusqlite::Connection::open(&goals_db).unwrap();
    db.execute_batch(
        "CREATE TABLE thread_goals (thread_id TEXT PRIMARY KEY, objective TEXT NOT NULL);",
    )
    .unwrap();
    db.execute(
        "INSERT INTO thread_goals (thread_id, objective) VALUES (?1, ?2)",
        rusqlite::params![session_id, objective],
    )
    .unwrap();
    drop(db);

    let rollout = paths.shared_codex_root.join(relative_rollout);
    let fixture_binary = temp.path().join("fixture-codex").into_os_string();
    let child = ChildProcessPlan::new(fixture_binary, first_overlay);
    maintain_shared_codex_session_after_child_exit(&child, &rollout);

    let expected = attached_text(&paths.shared_codex_root);
    let rewritten = fs::read_to_string(&rollout).unwrap();
    let entry: serde_json::Value = serde_json::from_str(rewritten.lines().nth(1).unwrap()).unwrap();
    assert_eq!(entry["payload"]["text"].as_str(), Some(expected.as_str()));
    let goal_objective: String = rusqlite::Connection::open(goals_db)
        .unwrap()
        .query_row(
            "SELECT objective FROM thread_goals WHERE thread_id = ?1",
            [session_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(goal_objective, expected);

    let second_home = paths.managed_profiles_root.join("second");
    prodex_shared_codex_fs::prepare_managed_codex_home(&paths, &second_home).unwrap();
    let second_overlay = prodex_optional_tools::prepare_prodex_overlay_home(
        &paths.managed_profiles_root,
        &second_home,
    )
    .unwrap();
    let resumed_attachments = second_overlay.join(attachment_dir);
    assert_eq!(
        fs::read(resumed_attachments.join(text_file)).unwrap(),
        b"pasted text"
    );
    assert_eq!(
        fs::read(resumed_attachments.join(image_file)).unwrap(),
        b"pasted image"
    );
}
