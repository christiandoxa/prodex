#[cfg(unix)]
use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;
#[cfg(unix)]
use std::process::Stdio;
#[cfg(unix)]
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(unix)]
use std::{fs, os::unix::fs::PermissionsExt};

#[path = "support/temp_dir.rs"]
mod temp_dir;
use temp_dir::TestDir;
#[path = "internal_commands/gateway.rs"]
mod gateway;
#[path = "support/test_wait.rs"]
mod test_wait;

fn fixture_unix_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn seed_update_check_cache(prodex_home: &Path) {
    secret_store::ensure_private_directory(prodex_home).unwrap();
    // Keep the release notice offline before dispatching commands.
    serde_json::to_writer(
        std::fs::File::create(prodex_home.join("update-check-codex-aligned-v1.json")).unwrap(),
        &serde_json::json!({"latest_version": env!("CARGO_PKG_VERSION"), "checked_at": fixture_unix_time()}),
    )
    .unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn session_current_uses_absolute_cwd_after_working_directory_is_removed() {
    let temp_dir = TestDir::new();
    let prodex_home = temp_dir.path.join("home");
    let removed_cwd = temp_dir.path.join("removed");
    let workspace = temp_dir.path.join("workspace");
    let shared_dir = temp_dir.path.join("shared");
    let sessions = shared_dir.join("sessions");
    fs::create_dir(&removed_cwd).unwrap();
    fs::create_dir(&workspace).unwrap();
    fs::create_dir_all(&sessions).unwrap();
    seed_update_check_cache(&prodex_home);
    let metadata = serde_json::json!({
        "type": "session_meta",
        "payload": { "id": "workspace-session", "cwd": workspace }
    });
    fs::write(
        sessions.join("workspace-session.jsonl"),
        format!("{metadata}\n"),
    )
    .unwrap();

    let output = Command::new("sh")
        .args([
            "-c",
            r#"cd "$1" && rmdir "$1" && exec "$2" session current --cwd "$3" --id-only"#,
            "prodex-session-current",
        ])
        .arg(&removed_cwd)
        .arg(env!("CARGO_BIN_EXE_prodex"))
        .arg(&workspace)
        .env("HOME", &temp_dir.path)
        .env("PRODEX_HOME", &prodex_home)
        .env("CODEX_HOME", &shared_dir)
        .env("PRODEX_SHARED_CODEX_HOME", &shared_dir)
        .env("PRODEX_RUNTIME_LOG_DIR", temp_dir.path.join("runtime"))
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"workspace-session\n");
}

#[cfg(unix)]
#[test]
fn log_stream_survives_low_nofile_limit_with_runtime_and_session_history() {
    let temp_dir = TestDir::new();
    let runtime_dir = temp_dir.path.join("runtime");
    let shared_dir = temp_dir.path.join("shared");
    let session_dir = shared_dir.join("sessions/2026/09/11");
    fs::create_dir_all(&runtime_dir).unwrap();
    fs::create_dir_all(&session_dir).unwrap();
    for index in 0..32 {
        fs::write(
            runtime_dir.join(format!("prodex-runtime-regression-{index:04}.log")),
            "event\n",
        )
        .unwrap();
        fs::write(
            session_dir.join(format!("session-{index:04}.jsonl")),
            "event\n",
        )
        .unwrap();
    }

    let mut child = Command::new("sh")
        .args([
            "-c",
            "ulimit -n 64; exec \"$1\" log stream --json",
            "prodex-log-fd-regression",
            env!("CARGO_BIN_EXE_prodex"),
        ])
        .env("PRODEX_HOME", temp_dir.path.join("home"))
        .env("PRODEX_SHARED_CODEX_HOME", &shared_dir)
        .env("PRODEX_RUNTIME_LOG_DIR", &runtime_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("prodex log should start under low RLIMIT_NOFILE");

    let deadline = Instant::now() + Duration::from_secs(3);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Too many open files") && !stderr.contains("EMFILE"),
        "prodex log hit the file descriptor limit: {stderr}"
    );
}

#[cfg(unix)]
#[test]
fn mcp_jsonl_bridge_reports_child_failure_without_waiting_for_stdin_eof() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_prodex"))
        .args([
            "__mcp-jsonl-bridge",
            "sh",
            "-c",
            "exec 1>&-; sleep 0.1; printf 'cohort mismatch: active daemon build differs\\n' >&2; exit 7",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("bridge should start");
    let held_stdin = child.stdin.take().expect("bridge stdin should be piped");
    let deadline = Instant::now() + Duration::from_secs(3);
    let status = loop {
        if let Some(status) = child.try_wait().expect("bridge status should be readable") {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("bridge waited for client stdin after its child exited");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .expect("bridge stderr should be piped")
        .read_to_string(&mut stderr)
        .expect("bridge stderr should be readable");
    drop(held_stdin);

    assert!(!status.success());
    assert!(
        stderr.contains("MCP server exited with status"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains("cohort mismatch: active daemon build differs"),
        "unexpected stderr: {stderr}"
    );
}

#[cfg(unix)]
#[test]
fn mcp_jsonl_bridge_forwards_a_reply_written_after_client_eof() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_prodex"))
        .args([
            "__mcp-jsonl-bridge",
            "sh",
            "-c",
            r#"IFS= read -r request || exit 3
                if IFS= read -r extra; then exit 4; fi
                sleep 0.1
                printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{}}'"#,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("bridge should start");
    let mut stdin = child.stdin.take().expect("bridge stdin should be piped");
    writeln!(stdin, r#"{{"jsonrpc":"2.0","id":1,"method":"fixture"}}"#).unwrap();
    drop(stdin);
    let output = child.wait_with_output().expect("bridge should exit");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        serde_json::json!({"jsonrpc":"2.0", "id":1, "result":{}}),
    );
}

#[cfg(unix)]
#[test]
fn mcp_jsonl_bridge_stops_child_when_client_stdin_closes() {
    let started_at = Instant::now();
    let output = Command::new(env!("CARGO_BIN_EXE_prodex"))
        .args(["__mcp-jsonl-bridge", "sh", "-c", "exec sleep 2"])
        .stdin(Stdio::null())
        .output()
        .expect("bridge should run");

    assert!(
        output.status.success(),
        "unexpected bridge failure: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        started_at.elapsed() < Duration::from_secs(1),
        "bridge should stop the child when client stdin closes"
    );
}

#[cfg(unix)]
#[test]
fn mcp_jsonl_bridge_stops_child_after_malformed_output() {
    let started_at = Instant::now();
    let mut child = Command::new(env!("CARGO_BIN_EXE_prodex"))
        .args([
            "__mcp-jsonl-bridge",
            "sh",
            "-c",
            "printf 'not-json\\n'; exec sleep 30",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("bridge should start");
    let held_stdin = child.stdin.take().expect("bridge stdin should be piped");
    let deadline = Instant::now() + Duration::from_secs(3);
    let status = loop {
        if let Some(status) = child.try_wait().expect("bridge status should be readable") {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("bridge did not stop after malformed output");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .expect("bridge stderr should be piped")
        .read_to_string(&mut stderr)
        .expect("bridge stderr should be readable");
    drop(held_stdin);

    assert!(!status.success());
    assert!(
        started_at.elapsed() < Duration::from_secs(3),
        "bridge should stop a child whose output is malformed"
    );
    assert!(
        stderr.contains("failed to parse MCP JSON line"),
        "unexpected stderr: {stderr}"
    );
}

#[cfg(unix)]
#[test]
fn sub_agent_exec_is_shell_free_preserves_streams_status_and_releases_slot() {
    let temp_dir = TestDir::new();
    let task_dir = temp_dir.path.join("task files");
    let slot_dir = temp_dir.path.join("slots");
    fs::create_dir_all(&task_dir).unwrap();
    fs::create_dir_all(&slot_dir).unwrap();
    fs::write(slot_dir.join("slot-00.lock"), "").unwrap();
    let fake_child = temp_dir.path.join("fake child '引用");
    fs::write(
        &fake_child,
        "#!/bin/sh\nif [ \"$PRODEX_TEST_CHILD_MODE\" = empty ]; then exit 0; fi\nprintf 'MARKER=%s\\n' \"$PRODEX_SUB_AGENT\" > \"$PRODEX_TEST_CAPTURE\"\nprintf 'ARG\\n%s\\n' \"$@\" >> \"$PRODEX_TEST_CAPTURE\"\nprintf 'child stdout\\n'\nprintf 'child stderr\\n' >&2\nexit 7\n",
    )
    .unwrap();
    fs::set_permissions(&fake_child, fs::Permissions::from_mode(0o700)).unwrap();
    let config = temp_dir.path.join("launcher config.json");
    fs::write(
        &config,
        serde_json::to_vec_pretty(&serde_json::json!({
            "executable": fake_child,
            "provider": "copilot",
            "model": "model exact '引用",
            "effort": "xhigh",
            "local-url": null,
            "presidio-enabled": true,
            "max-concurrency": { "value": 1, "source": "custom" },
            "slot-dir": slot_dir,
            "task-dir": task_dir,
            "task-max-bytes": 65_536,
            "recursion-marker": "PRODEX_SUB_AGENT"
        }))
        .unwrap(),
    )
    .unwrap();
    let capture = temp_dir.path.join("captured argv.txt");
    let task = "spaces 'apostrophe' \"quotes\"\nUnicode 任务; $(printf shell-expanded) & |";

    for name in ["first task.txt", "second task.txt"] {
        let task_file = task_dir.join(name);
        fs::write(&task_file, task).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_prodex"))
            .args(["__sub-agent-exec", "--config"])
            .arg(&config)
            .arg("--task-file")
            .arg(&task_file)
            .env("PATH", "")
            .env("PRODEX_TEST_CAPTURE", &capture)
            .output()
            .expect("internal launcher should run without prodex in PATH");
        assert_eq!(
            output.status.code(),
            Some(7),
            "stdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "child stdout\n");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("child stderr\n"), "{stderr}");
        assert!(
            stderr.contains("sub-agent child exited with status 7"),
            "{stderr}"
        );
        assert!(!task_file.exists());

        let argv = fs::read_to_string(&capture).unwrap();
        assert!(argv.starts_with("MARKER=1\n"), "{argv}");
        assert_eq!(argv.matches("ARG\n--no-sub-agent\n").count(), 1);
        assert_eq!(argv.matches("ARG\n--presidio\n").count(), 1);
        assert!(!argv.contains("ARG\n--no-presidio\n"));
        assert!(argv.contains("ARG\n--provider\nARG\ncopilot\n"));
        assert!(argv.contains("ARG\n--model\nARG\nmodel exact '引用\n"));
        assert!(argv.contains("ARG\n-c\nARG\nmodel_reasoning_effort=xhigh\n"));
        assert!(argv.contains("ARG\nexec\n"));
        assert_eq!(argv.matches(task).count(), 1, "{argv}");
        assert!(!argv.contains("00000000-0000-7000-8000-000000000042"));
    }

    let empty_task = task_dir.join("empty task.txt");
    fs::write(&empty_task, "empty result task").unwrap();
    let empty_output = Command::new(env!("CARGO_BIN_EXE_prodex"))
        .args(["__sub-agent-exec", "--config"])
        .arg(&config)
        .arg("--task-file")
        .arg(&empty_task)
        .env("PRODEX_TEST_CHILD_MODE", "empty")
        .output()
        .expect("empty-result launcher should run");
    assert_eq!(empty_output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&empty_output.stderr)
            .contains("sub-agent child completed without output")
    );
    assert!(!empty_task.exists());

    let recursive_task = task_dir.join("recursive task.txt");
    fs::write(&recursive_task, "recursive result task").unwrap();
    let recursive_output = Command::new(env!("CARGO_BIN_EXE_prodex"))
        .args(["__sub-agent-exec", "--config"])
        .arg(&config)
        .arg("--task-file")
        .arg(&recursive_task)
        .env("PRODEX_SUB_AGENT", "1")
        .output()
        .expect("recursive launcher should run");
    assert_eq!(recursive_output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&recursive_output.stderr)
            .contains("hidden sub-agent launcher cannot be invoked recursively")
    );
    assert!(recursive_task.exists());
}

#[cfg(unix)]
#[test]
fn sub_agent_exec_sigterm_reaps_child_and_releases_slot() {
    let temp_dir = TestDir::new();
    let task_dir = temp_dir.path.join("tasks");
    let slot_dir = temp_dir.path.join("slots");
    fs::create_dir_all(&task_dir).unwrap();
    fs::create_dir_all(&slot_dir).unwrap();
    fs::write(slot_dir.join("slot-00.lock"), "").unwrap();
    let fake_child = temp_dir.path.join("blocking child");
    fs::write(
        &fake_child,
        "#!/bin/sh\nif [ \"$PRODEX_TEST_CHILD_MODE\" = quick ]; then printf '%s\\n' 'quick child output'; exit 0; fi\nprintf '%s\\n' \"$$\" > \"$PRODEX_TEST_CHILD_PID_FILE\"\nexec sleep 30\n",
    )
    .unwrap();
    fs::set_permissions(&fake_child, fs::Permissions::from_mode(0o700)).unwrap();
    let config = temp_dir.path.join("config.json");
    fs::write(
        &config,
        serde_json::to_vec(&serde_json::json!({
            "executable": fake_child,
            "provider": "openai",
            "model": null,
            "effort": null,
            "local-url": null,
            "presidio-enabled": false,
            "max-concurrency": { "value": 1, "source": "custom" },
            "slot-dir": slot_dir,
            "task-dir": task_dir,
            "task-max-bytes": 65_536,
            "recursion-marker": "PRODEX_SUB_AGENT"
        }))
        .unwrap(),
    )
    .unwrap();
    let task_file = task_dir.join("first.txt");
    fs::write(&task_file, "narrow task").unwrap();
    let child_pid_file = temp_dir.path.join("child.pid");
    let mut launcher = Command::new(env!("CARGO_BIN_EXE_prodex"))
        .args(["__sub-agent-exec", "--config"])
        .arg(&config)
        .arg("--task-file")
        .arg(&task_file)
        .env("PRODEX_TEST_CHILD_PID_FILE", &child_pid_file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(3);
    while !child_pid_file.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    if !child_pid_file.exists() {
        let _ = launcher.kill();
        let _ = launcher.wait();
        panic!("sub-agent child did not become active");
    }
    let child_pid = fs::read_to_string(&child_pid_file)
        .unwrap()
        .trim()
        .parse::<i32>()
        .unwrap();
    assert_eq!(
        unsafe { libc::kill(launcher.id() as i32, libc::SIGTERM) },
        0
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    let status = loop {
        if let Some(status) = launcher.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = unsafe { libc::kill(child_pid, libc::SIGKILL) };
            let _ = launcher.kill();
            let _ = launcher.wait();
            panic!("sub-agent launcher ignored SIGTERM");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(!status.success());
    assert_eq!(unsafe { libc::kill(child_pid, 0) }, -1);
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    );

    let retry_task = task_dir.join("retry.txt");
    fs::write(&retry_task, "retry task").unwrap();
    let retry = Command::new(env!("CARGO_BIN_EXE_prodex"))
        .args(["__sub-agent-exec", "--config"])
        .arg(&config)
        .arg("--task-file")
        .arg(&retry_task)
        .env("PRODEX_TEST_CHILD_MODE", "quick")
        .output()
        .unwrap();
    assert!(
        retry.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&retry.stderr)
    );
}

#[test]
fn runtime_goal_notify_rejects_an_invalid_marker_path() {
    let temp_dir = TestDir::new();
    let prodex_home = temp_dir.path.join("prodex-home");
    let marker_path = temp_dir.path.join("outside-monitor.marker");
    let output = Command::new(env!("CARGO_BIN_EXE_prodex"))
        .arg("__runtime-goal-session-notify")
        .arg(&marker_path)
        .arg(r#"{"session_id":"00000000-0000-4000-8000-000000000001"}"#)
        .env("PRODEX_HOME", &prodex_home)
        .output()
        .expect("runtime goal notify hook should run");

    assert!(!output.status.success());
    assert!(!marker_path.exists());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("invalid runtime goal session marker path"),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(unix)]
#[test]
fn opencode_login_and_super_launch_share_the_console_auth_helper() {
    let temp = TestDir::new();
    let home = &temp.path;
    let cli = home.join("opencode-console");
    let codex = home.join("fixture-codex");
    let signed_in = home.join("signed-in");
    let launch_args = home.join("launch-args");
    fs::write(
        &cli,
        r#"#!/bin/sh
case "$*" in
    login) test -z "${OPENCODE_API_KEY:-}" && touch "$FIXTURE_SIGNED_IN" ;;
    token) test -f "$FIXTURE_SIGNED_IN" && printf '%s\n' fixture-console-token ;;
    *) exit 89 ;;
esac
"#,
    )
    .unwrap();
    fs::write(
        &codex,
        r#"#!/bin/sh
case "$*" in
    --version) echo 'codex-cli 0.172.0'; exit ;;
    'app-server --help') exit ;;
    *'app-server --stdio')
        while IFS= read -r request; do
            case "$request" in
                *'"id":1,'*) echo '{"jsonrpc":"2.0","id":1,"result":{}}' ;;
                *'"id":2,'*) echo '{"jsonrpc":"2.0","id":2,"result":{"data":[]}}' ;;
                *'"id":4,'*) echo '{"jsonrpc":"2.0","id":4,"result":{"data":[]}}' ;;
            esac
        done
        exit
        ;;
esac
printf '%s\n' "$@" > "$FIXTURE_LAUNCH_ARGS"
test -z "${OPENAI_API_KEY:-}" || exit 90
if test -z "${OPENCODE_API_KEY:-}"; then
    test "$(opencode-console token)" = fixture-console-token || exit 91
fi
"#,
    )
    .unwrap();
    for binary in [&cli, &codex] {
        fs::set_permissions(binary, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let prodex = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_prodex"));
        cmd.current_dir(home)
            .env("HOME", home)
            .env("PRODEX_HOME", home.join("prodex"))
            .env("PRODEX_SHARED_CODEX_HOME", home.join("shared"))
            .env("CODEX_HOME", home.join("codex"))
            .env("CLAUDE_CONFIG_DIR", home.join("claude"))
            .env("PRODEX_RUNTIME_LOG_DIR", home.join("runtime"))
            .env("PRODEX_CODEX_BIN", &codex)
            .env("FIXTURE_SIGNED_IN", &signed_in)
            .env("FIXTURE_LAUNCH_ARGS", &launch_args)
            .env(
                "PATH",
                std::env::join_paths([
                    home.as_path(),
                    std::path::Path::new("/usr/bin"),
                    std::path::Path::new("/bin"),
                ])
                .unwrap(),
            )
            .env_remove("OPENCODE_API_KEY")
            .env("OPENAI_API_KEY", "fixture-unrelated-key");
        cmd
    };

    let login = prodex()
        .args(["login", "--with-opencode"])
        .env("OPENCODE_API_KEY", "fixture-unused-key")
        .output()
        .unwrap();
    assert!(
        login.status.success(),
        "{}",
        String::from_utf8_lossy(&login.stderr)
    );
    assert!(signed_in.exists());

    for key in [None, Some("fixture-opencode-key")] {
        let mut cmd = prodex();
        if let Some(key) = key {
            cmd.env("OPENCODE_API_KEY", key);
        }
        let launch = cmd
            .args([
                "s",
                "--provider",
                "opencode",
                "--no-presidio",
                "--no-sub-agent",
                "exec",
                "hello",
            ])
            .output()
            .unwrap();
        assert!(
            launch.status.success(),
            "{}",
            String::from_utf8_lossy(&launch.stderr)
        );
        let argv = fs::read_to_string(&launch_args).unwrap();
        assert!(
            argv.contains("model_provider=\"prodex-opencode\""),
            "{argv}"
        );
        assert!(argv.contains("model=\"kimi-k3\""), "{argv}");
        let provider = argv
            .lines()
            .find(|arg| arg.starts_with("model_providers.prodex-opencode={"))
            .expect("OpenCode provider table should be present");
        assert!(
            provider.contains("https://opencode.ai/inference/go/openai/v1"),
            "{provider}"
        );
        assert!(provider.contains("wire_api = \"responses\""), "{provider}");
        if let Some(key) = key {
            assert!(
                provider.contains("env_key = \"OPENCODE_API_KEY\""),
                "{provider}"
            );
            assert!(!argv.contains(key));
        } else {
            assert!(provider.contains(cli.to_str().unwrap()), "{provider}");
            assert!(provider.contains("args = [\"token\"]"), "{provider}");
        }
        assert!(!argv.contains("fixture-console-token"));
    }
}
