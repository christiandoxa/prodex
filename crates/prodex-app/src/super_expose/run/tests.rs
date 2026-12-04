use super::{
    ExposeAuditLog, OUTPUT_MAX_BYTES, RunManager, RunRecord, RunState, append_output,
    build_child_args, events_page, new_run_id, push_event, summary_json,
};
use crate::test_support::{TestEnvVarGuard, TestTempDir};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

#[test]
fn dropping_run_manager_cancels_work_while_worker_handles_exist() {
    use std::sync::atomic::Ordering;

    let root = TestTempDir::new("expose-run-shutdown");
    let manager = manager_with_test_log(root.path());
    let mut running = record();
    running.state = RunState::Running;
    let cancel = Arc::clone(&running.cancel);
    manager
        .inner
        .state
        .lock()
        .unwrap()
        .runs
        .insert("fixture-run".to_string(), running);
    let worker = manager.worker_handle();
    drop(manager.worker_handle());
    assert!(!cancel.load(Ordering::SeqCst));

    drop(manager);

    assert!(cancel.load(Ordering::SeqCst));
    assert!(worker.inner.state.lock().unwrap().shutting_down);
}

#[test]
fn expose_output_preserves_line_redaction_and_utf8_across_pipe_reads() {
    use std::io::Read;

    let root = TestTempDir::new("expose-run-output");
    let manager = manager_with_test_log(root.path());
    let run_id = "fixture-run";
    manager
        .inner
        .state
        .lock()
        .unwrap()
        .runs
        .insert(run_id.to_string(), record());
    let reader = b"Authorization: Bearer "
        .as_slice()
        .chain(b"fixture-token \xf0\x9f".as_slice())
        .chain(b"\xa6\x80\n".as_slice());

    super::spawn_reader(
        manager.worker_handle(),
        run_id.to_string(),
        reader,
        "stdout",
    )
    .join()
    .unwrap()
    .unwrap();

    assert_eq!(
        manager.result(run_id).unwrap()["output"],
        "Authorization: Bearer <redacted> 🦀\n",
    );
}

#[test]
fn expose_output_reports_an_oversized_line_and_resumes_on_the_next_line() {
    use std::io::{self, Read};

    let root = TestTempDir::new("expose-large-output");
    let manager = manager_with_test_log(root.path());
    let run_id = "fixture-run";
    manager
        .inner
        .state
        .lock()
        .unwrap()
        .runs
        .insert(run_id.to_string(), record());
    let reader = io::repeat(b'x')
        .take(OUTPUT_MAX_BYTES as u64 + 1)
        .chain(b"\nnext line\n".as_slice());

    super::spawn_reader(
        manager.worker_handle(),
        run_id.to_string(),
        reader,
        "stdout",
    )
    .join()
    .unwrap()
    .unwrap();

    let result = manager.result(run_id).unwrap();
    assert_eq!(result["output"], "next line\n");
    assert_eq!(result["output_truncated"], true);
}

#[cfg(unix)]
#[test]
fn expose_releases_run_when_a_descendant_keeps_output_open() {
    use super::{
        Command, Duration, Stdio, join_child_readers, poll_child_status, spawn_child_readers,
        spawn_registered_child,
    };
    use std::time::Instant;

    let root = TestTempDir::new("expose-held-pipes");
    let manager = manager_with_test_log(root.path());
    let run_id = "fixture-run";
    let running = record();
    let child = Arc::clone(&running.child);
    let cancel = Arc::clone(&running.cancel);
    manager
        .inner
        .state
        .lock()
        .unwrap()
        .runs
        .insert(run_id.to_string(), running);
    let mut command = Command::new("sh");
    command
        .args(["-c", "printf 'finished\\n'; sleep 4 & exit 0"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::configure_child_process_group(&mut command, true);
    let pipes = spawn_registered_child(command, &child).unwrap();
    let readers = spawn_child_readers(&manager, run_id, pipes.stdout, pipes.stderr);
    let status = poll_child_status(&child, &cancel).unwrap();
    let started = Instant::now();

    assert!(join_child_readers(readers, &child));

    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(status.success());
    assert_eq!(manager.result(run_id).unwrap()["output"], "finished\n");
}

fn manager_with_test_log(root: &Path) -> RunManager {
    let _log_dir = TestEnvVarGuard::set("PRODEX_RUNTIME_LOG_DIR", &root.to_string_lossy());
    let prodex_cli::Commands::Super(args) =
        prodex_cli::parse_cli_command_from(["prodex", "s", "--no-presidio"]).unwrap()
    else {
        panic!("expected Super arguments");
    };
    RunManager::new(
        root.to_path_buf(),
        *args,
        ExposeAuditLog::new().unwrap(),
        "fixture-instance".to_string(),
    )
}

pub(super) fn record() -> RunRecord {
    RunRecord {
        state: RunState::Queued,
        created_at: 1,
        started_at: None,
        finished_at: None,
        exit_status: None,
        output: String::new(),
        output_truncated: false,
        events: VecDeque::new(),
        next_seq: 0,
        cancel: Arc::new(AtomicBool::new(false)),
        child: Arc::new(Mutex::new(None)),
        provider: Some("openai".to_string()),
        model: Some("gpt-test".to_string()),
        reasoning_effort: Some("high".to_string()),
    }
}

#[test]
fn child_args_use_normal_super_exec_lifecycle() {
    let prodex_cli::Commands::Super(args) =
        prodex_cli::parse_cli_command_from(["prodex", "s", "--no-presidio"]).unwrap()
    else {
        panic!("expected super args");
    };
    let child = build_child_args(&args).expect("child argument plan should succeed");
    assert_eq!(child.first().and_then(|value| value.to_str()), Some("s"));
    assert!(child.iter().any(|value| value == "--full-access"));
    assert_eq!(
        child
            .iter()
            .rev()
            .take(2)
            .map(|value| value.to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
        vec!["-".to_string(), "exec".to_string()]
    );
}

#[test]
fn native_agy_child_args_do_not_receive_codex_exec_or_generated_config() {
    let prodex_cli::Commands::Super(mut args) = prodex_cli::parse_cli_command_from([
        "prodex",
        "s",
        "gemini",
        "--cli",
        "agy",
        "--no-presidio",
    ])
    .unwrap() else {
        panic!("expected super args");
    };
    args.codex_args = vec![
        OsString::from("-c"),
        OsString::from("model_provider=\"gemini\""),
        OsString::from("--config"),
        OsString::from("model_reasoning_effort=\"max\""),
        OsString::from("--prompt"),
        OsString::from("review"),
    ];
    let child = build_child_args(&args).expect("child argument plan should succeed");
    assert!(child.iter().any(|value| value == "--cli"));
    assert!(child.iter().any(|value| value == "agy"));
    assert!(child.iter().any(|value| value == "--prompt"));
    assert!(child.iter().any(|value| value == "review"));
    assert!(!child.iter().any(|value| value == "exec" || value == "-"));
    assert!(!child.iter().any(|value| {
        let value = value.to_string_lossy();
        value.contains("model_provider") || value.contains("model_reasoning_effort")
    }));
}

#[test]
fn sub_agent_url_and_concurrency_are_forwarded() {
    let prodex_cli::Commands::Super(args) = prodex_cli::parse_cli_command_from([
        "prodex",
        "s",
        "--sub-agent",
        "--sub-agent-provider",
        "openai",
        "--sub-agent-url",
        "http://127.0.0.1:8787/v1",
        "--sub-agent-max-concurrency",
        "3",
        "--no-presidio",
    ])
    .unwrap() else {
        panic!("expected super args");
    };
    let child = build_child_args(&args).expect("child argument plan should succeed");
    let rendered = child
        .iter()
        .map(|value| value.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert!(
        rendered
            .windows(2)
            .any(|pair| pair == ["--sub-agent-url", "http://127.0.0.1:8787/v1"])
    );
    assert!(
        rendered
            .windows(2)
            .any(|pair| pair == ["--sub-agent-max-concurrency", "3"])
    );
}

#[test]
fn run_ids_match_the_04294_opaque_shape() {
    let one = new_run_id().expect("first run id");
    let two = new_run_id().expect("second run id");
    assert_ne!(one, two);
    assert!(one.starts_with("spr_"));
    assert_eq!(one.len(), 26);
    assert!(
        one.bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    );
}

#[test]
fn event_retention_and_pagination_match_04294() {
    let mut record = record();
    for index in 0..300 {
        push_event(&mut record, "stdout", &format!("event-{index}"));
    }
    assert_eq!(record.events.len(), 256);
    assert_eq!(record.events.front().map(|event| event.seq), Some(44));
    assert_eq!(record.next_seq, 300);

    let page = events_page(&record, 0, 64);
    assert_eq!(page.events.len(), 64);
    assert_eq!(page.events.first().map(|event| event.seq), Some(44));
    assert_eq!(page.events.last().map(|event| event.seq), Some(107));
    assert_eq!(page.next_seq, 300);
    assert!(page.truncated);

    let next = events_page(&record, 107, 64);
    assert_eq!(next.events.first().map(|event| event.seq), Some(108));
    assert!(!next.truncated);
}

#[test]
fn stdout_events_continue_after_aggregate_output_is_truncated() {
    let mut record = record();
    record.output = "x".repeat(OUTPUT_MAX_BYTES);
    append_output(&mut record, "stdout", b"later-output");
    assert_eq!(record.output.len(), OUTPUT_MAX_BYTES);
    assert!(record.output_truncated);
    assert!(
        record
            .events
            .iter()
            .any(|event| event.event_type == "stdout" && event.text == "later-output")
    );
    assert_eq!(
        record
            .events
            .iter()
            .filter(|event| event.event_type == "output_truncated")
            .count(),
        1
    );
}

#[test]
fn summary_keeps_provider_model_and_effort_metadata() {
    let record = record();
    let summary = summary_json("spr_fixture", &record);
    assert_eq!(summary["provider"], "openai");
    assert_eq!(summary["model"], "gpt-test");
    assert_eq!(summary["reasoning_effort"], "high");
    assert_eq!(summary["state"], "queued");
}
