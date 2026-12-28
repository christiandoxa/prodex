use super::*;

#[test]
fn run_auto_rotates_active_profile_when_current_is_blocked() {
    let fixture = setup_fixture();

    let output = run_prodex(&fixture, &["run"]);

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Quota preflight blocked profile 'main'"));
    assert!(stderr.contains("profile 'second'"));
    assert_eq!(active_profile(&fixture.prodex_home), "second");
    assert_eq!(
        fs::read_to_string(&fixture.codex_log)
            .expect("failed to read codex log")
            .trim(),
        fixture.second_home.display().to_string()
    );
}

#[test]
fn run_auto_rotate_flag_rotates_active_profile_when_current_is_blocked() {
    let fixture = setup_fixture();

    let output = run_prodex(&fixture, &["run", "--auto-rotate"]);

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Quota preflight blocked profile 'main'"));
    assert!(stderr.contains("profile 'second'"));
    assert_eq!(active_profile(&fixture.prodex_home), "second");
    assert_eq!(
        fs::read_to_string(&fixture.codex_log)
            .expect("failed to read codex log")
            .trim(),
        fixture.second_home.display().to_string()
    );
}

#[test]
fn explicit_profile_auto_rotates_by_default() {
    let fixture = setup_fixture();

    let output = run_prodex(&fixture, &["run", "--profile", "main"]);

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("Auto-rotating to profile 'second'."));
    assert_eq!(active_profile(&fixture.prodex_home), "second");
    assert_eq!(
        fs::read_to_string(&fixture.codex_log)
            .expect("failed to read codex log")
            .trim(),
        fixture.second_home.display().to_string()
    );
}

#[test]
fn run_exec_preserves_prompt_and_piped_stdin() {
    let fixture = setup_fixture();
    let args_log = fixture.codex_args_log.display().to_string();
    let stdin_log = fixture.codex_stdin_log.display().to_string();

    let output = run_prodex_with_env_and_stdin(
        &fixture,
        &[
            "run",
            "--profile",
            "main",
            "--no-auto-rotate",
            "--skip-quota-check",
            "exec",
            "summarize concisely",
        ],
        &[
            ("TEST_CODEX_ARGS_LOG", args_log.as_str()),
            ("TEST_CODEX_STDIN_LOG", stdin_log.as_str()),
        ],
        "piped input\n",
    );

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(active_profile(&fixture.prodex_home), "main");
    assert_eq!(
        fs::read_to_string(&fixture.codex_log)
            .expect("failed to read codex log")
            .trim(),
        fixture.main_home.display().to_string()
    );
    let recorded_args =
        fs::read_to_string(&fixture.codex_args_log).expect("failed to read codex args log");
    let recorded_args = recorded_args.lines().collect::<Vec<_>>();
    assert_eq!(recorded_args.first(), Some(&"exec"));
    assert_eq!(recorded_args.last(), Some(&"summarize concisely"));
    let generated = &recorded_args[1..recorded_args.len() - 1];
    assert_eq!(generated.len() % 2, 0);
    assert!(generated.as_chunks::<2>().0.iter().all(|pair| {
        let Some((key, value)) = pair[1].split_once('=') else {
            return false;
        };
        // The Windows batch fixture doubles quotes while logging arguments.
        let value = value.trim_matches('"');
        pair[0] == "-c"
            && ((key == "model_provider" && value == "openai")
                || (key == "openai_base_url" && value.starts_with("http://127.0.0.1:"))
                || (key == "experimental_realtime_ws_base_url"
                    && value.starts_with("http://127.0.0.1:")))
    }));
    assert!(
        generated
            .iter()
            .any(|arg| arg.split_once('=').is_some_and(|(key, value)| {
                key == "openai_base_url" && value.trim_matches('"').starts_with("http://127.0.0.1:")
            }))
    );
    assert_eq!(
        fs::read_to_string(&fixture.codex_stdin_log)
            .expect("failed to read codex stdin log")
            .trim_end(),
        "piped input"
    );
}

#[test]
fn run_exec_remote_keeps_the_server_in_control() {
    let fixture = setup_fixture();
    let args = [
        "exec",
        "resume",
        "--remote=ws://127.0.0.1:12345",
        "--remote-auth-token-env",
        "TEST_REMOTE_TOKEN",
        "00000000-0000-4000-8000-000000000001",
        "--json",
        "continue remotely",
    ];
    let output = run_prodex_with_env(
        &fixture,
        &[&["run"], args.as_slice()].concat(),
        &[(
            "TEST_CODEX_ARGS_LOG",
            fixture.codex_args_log.to_str().unwrap(),
        )],
    );

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(&fixture.codex_args_log)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        args
    );
    assert_eq!(fixture.usage_server.max_concurrent_requests(), 0);
    assert_eq!(active_profile(&fixture.prodex_home), "main");
}

#[test]
fn run_cloud_preserves_native_arguments_and_profile_without_quota_preflight() {
    let fixture = setup_fixture();
    let args_log = [(
        "TEST_CODEX_ARGS_LOG",
        fixture.codex_args_log.to_str().unwrap(),
    )];
    for (args, expected, home) in [
        (
            &["--cloud", "--env", "example-environment"][..],
            &["--cloud", "--env", "example-environment"][..],
            &fixture.main_home,
        ),
        (
            &[
                "run",
                "--profile",
                "second",
                "resume",
                "--cloud",
                "00000000-0000-4000-8000-000000000001",
            ][..],
            &["resume", "--cloud", "00000000-0000-4000-8000-000000000001"][..],
            &fixture.second_home,
        ),
        (
            &[
                "exec",
                "--cloud",
                "--env",
                "example-environment",
                "--json",
                "start a task",
            ][..],
            &[
                "exec",
                "--cloud",
                "--env",
                "example-environment",
                "--json",
                "start a task",
            ][..],
            &fixture.main_home,
        ),
        (
            &[
                "run",
                "--profile",
                "second",
                "e",
                "resume",
                "--cloud",
                "--json",
                "00000000-0000-4000-8000-000000000001",
                "continue the task",
            ][..],
            &[
                "e",
                "resume",
                "--cloud",
                "--json",
                "00000000-0000-4000-8000-000000000001",
                "continue the task",
            ][..],
            &fixture.second_home,
        ),
    ] {
        let output = run_prodex_with_env(&fixture, args, &args_log);

        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            fs::read_to_string(&fixture.codex_args_log)
                .unwrap()
                .lines()
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            fs::read_to_string(&fixture.codex_log).unwrap().trim(),
            home.to_str().unwrap()
        );
        #[cfg(unix)]
        if expected.contains(&"--json") {
            let run = run_prodex_with_pty_prompt_answers(&fixture, args, &args_log, &[]);
            assert!(run.output.status.success(), "{:?}", run.tty_output);
            let events = run
                .tty_output
                .lines()
                .map(serde_json::from_str::<serde_json::Value>)
                .collect::<Result<Vec<_>, _>>()
                .unwrap_or_else(|error| panic!("{error}: {:?}", run.tty_output));
            assert_eq!(events.last().unwrap()["type"], "turn.completed");
        }
    }
    assert_eq!(fixture.usage_server.max_concurrent_requests(), 0);
    assert_eq!(active_profile(&fixture.prodex_home), "main");
}

#[test]
fn explicit_profile_can_disable_auto_rotate() {
    let fixture = setup_fixture();

    let output = run_prodex(&fixture, &["run", "--profile", "main", "--no-auto-rotate"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Other profiles that look ready: second")
    );
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("Rerun without `--no-auto-rotate` to allow fallback.")
    );
    assert_eq!(active_profile(&fixture.prodex_home), "main");
    assert!(!fixture.codex_log.exists());
    assert_eq!(
        fixture.main_home.file_name().and_then(|name| name.to_str()),
        Some("main")
    );
}

#[test]
fn run_preflight_checks_fallback_profiles_in_parallel() {
    let fixture = setup_fixture();
    add_managed_profile(&fixture, "third", "third-account");
    fixture.usage_server.set_delay_ms(250);

    let output = run_prodex(&fixture, &["run", "--profile", "main", "--no-auto-rotate"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("Other profiles that look ready: third, second")
    );
    assert!(
        fixture.usage_server.max_concurrent_requests() >= 2,
        "fallback profile checks never overlapped"
    );
}

#[test]
fn run_without_profile_keeps_the_active_ready_account() {
    let fixture = setup_fixture();
    add_managed_profile(&fixture, "elite", "elite-account");
    let mut state = read_state(&fixture.prodex_home);
    state["active_profile"] = Value::String("second".to_string());
    write_json(&fixture.prodex_home.join("state.json"), &state);

    let output = run_prodex(&fixture, &["run"]);

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(active_profile(&fixture.prodex_home), "second");
    assert_eq!(
        fs::read_to_string(&fixture.codex_log)
            .expect("failed to read codex log")
            .trim(),
        fixture.second_home.display().to_string()
    );
    assert!(!String::from_utf8_lossy(&output.stderr).contains("Auto-selecting profile"));
}

#[cfg(any(unix, windows))]
#[test]
fn run_recovers_when_runtime_broker_registry_points_to_a_dead_pid() {
    let fixture = setup_fixture();
    let mut child = spawn_prodex_with_env(
        &fixture,
        &["run", "--profile", "main", "--skip-quota-check"],
        &[("TEST_LONG_RUNNING_RUN", "5")],
    );

    let registry_path = wait_for_runtime_broker_registry_path(&fixture.prodex_home);
    let initial_registry: Value =
        serde_json::from_slice(&fs::read(&registry_path).expect("failed to read registry"))
            .expect("failed to parse registry");
    let initial_pid = initial_registry["pid"]
        .as_u64()
        .expect("registry pid should be numeric") as u32;
    assert!(
        initial_pid > 0,
        "registry should contain a live broker pid before failure"
    );

    #[cfg(unix)]
    let kill_status = Command::new("kill")
        .arg("-9")
        .arg(initial_pid.to_string())
        .status()
        .expect("failed to kill broker pid");
    #[cfg(windows)]
    let kill_status = {
        let initial_pid = initial_pid.to_string();
        Command::new("taskkill")
            .args(["/PID", initial_pid.as_str(), "/F"])
            .status()
            .expect("failed to kill broker pid")
    };
    assert!(kill_status.success(), "failed to kill broker pid");

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_file(&fixture.codex_log);

    let mut recovered_child = spawn_prodex_with_env(
        &fixture,
        &["run", "--profile", "main", "--skip-quota-check"],
        &[("TEST_LONG_RUNNING_RUN", "5")],
    );
    let recovered_registry: Value = crate::test_wait::wait_for_poll(
        "fresh runtime broker registry",
        std::time::Duration::from_secs(30),
        std::time::Duration::from_millis(10),
        || {
            // Smart Context owns a launch-local runtime and its registration key.
            // A killed process leaves its old file behind; the recovered launch
            // must publish a new live registration, not overwrite that dead key.
            fs::read_dir(&fixture.prodex_home)
                .ok()?
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| {
                            name.starts_with("runtime-broker-") && name.ends_with(".json")
                        })
                })
                .filter_map(|path| serde_json::from_slice::<Value>(&fs::read(path).ok()?).ok())
                .find(|registry| {
                    registry["pid"]
                        .as_u64()
                        .is_some_and(|pid| pid > 0 && pid != u64::from(initial_pid))
                })
        },
    );
    let recovered_pid = recovered_registry["pid"]
        .as_u64()
        .expect("recovered registry pid should be numeric") as u32;
    assert_ne!(
        recovered_pid, initial_pid,
        "a stale broker registry should be replaced by a fresh broker process"
    );
    let recovered_codex_home = crate::test_wait::wait_for_poll(
        "Codex launch through recovered broker",
        std::time::Duration::from_secs(30),
        std::time::Duration::from_millis(10),
        || {
            fs::read_to_string(&fixture.codex_log)
                .ok()
                .filter(|content| !content.trim().is_empty())
        },
    );
    let _ = recovered_child.kill();
    let _ = recovered_child.wait();
    assert_eq!(
        recovered_codex_home.trim(),
        fixture.main_home.display().to_string()
    );
}

#[cfg(unix)]
fn rex_fixture() -> Fixture {
    let fixture = setup_fixture();
    fs::write(
        &fixture.codex_bin,
        r#"#!/usr/bin/env python3
import json, os, shlex, signal, subprocess, sys
assert "OSC7577_TOKEN" not in os.environ
if sys.argv[1:] == ["app-server", "--help"]:
    print("Codex app-server")
    sys.exit(0)
if "--version" in sys.argv:
    print("codex-cli 0.180.0")
    sys.exit(0)
if "--stdio" in sys.argv:
    for line in sys.stdin:
        request = json.loads(line)
        if "id" in request:
            print(json.dumps({"id": request["id"], "result": {"data": []}}), flush=True)
    sys.exit(0)
if "--listen" in sys.argv:
    import socket
    server = socket.socket(socket.AF_UNIX)
    server.bind(sys.argv[sys.argv.index("--listen")+1].removeprefix("unix://"))
    server.listen()
    while True:
        server.accept()[0].close()
if "--remote" in sys.argv:
    import pathlib, tomllib
    config = tomllib.loads((pathlib.Path(os.environ["CODEX_HOME"]) / "config.toml").read_text())
    assert config["sandbox_mode"] == "danger-full-access"
    hook = config["hooks"]["SessionStart"][0]["hooks"][0]["command"]
    subprocess.run(shlex.split(hook), input=json.dumps({"session_id": "01900000-0000-7000-8000-000000000001"}), text=True, check=True)
    input()
    sys.exit(0)
if "remote-control" in sys.argv:
    assert not any(arg.startswith("hooks.SessionStart=") for arg in sys.argv)
    sys.exit(0)
hook = next(arg for arg in sys.argv if arg.startswith("hooks.SessionStart="))
command, _ = json.JSONDecoder().raw_decode(hook.split("command=", 1)[1])
notify = json.loads(next(arg[7:] for arg in sys.argv if arg.startswith("notify=")))
for n in (1, 2):
    session = f"01900000-0000-7000-8000-{n:012d}"
    subprocess.run(shlex.split(command), input=json.dumps({"session_id": session}), text=True, check=True)
    subprocess.run(notify + [json.dumps({"thread-id":"01900000-0000-7000-8000-000000000099"})], check=True)
    input()
    if "TEST_EXIT_CODE" in os.environ:
        sys.exit(int(os.environ["TEST_EXIT_CODE"]))
    if n == 1:
        os.kill(os.getppid(), signal.SIGCONT)
        input()
"#,
    )
    .unwrap();
    fixture
}

#[cfg(unix)]
#[test]
fn rex_resume_follows_the_live_session_without_passing_the_token_to_codex() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let fixture = rex_fixture();
    let token = "dummy-token-replace-me";
    let first = STANDARD.encode("01900000-0000-7000-8000-000000000001");
    let second = STANDARD.encode("01900000-0000-7000-8000-000000000002");
    let run = run_prodex_with_pty_prompt_answers(
        &fixture,
        &[
            "run",
            "--skip-quota-check",
            "--no-auto-rotate",
            "--no-proxy",
            "-C",
            "tests",
            "private prompt",
        ],
        &[("OSC7577_TOKEN", token)],
        &[(&first, "\n"), (&first, "\n"), (&second, "\n")],
    );
    assert!(run.output.status.success(), "{:?}", run.tty_output);
    assert!(!run.tty_output.contains(token));
    let records = run
        .tty_output
        .split("\x1b]7577;")
        .skip(1)
        .map(|r| r.split_once("\x1b\\").unwrap().0)
        .collect::<Vec<_>>();
    assert_eq!(records.len(), 4);
    let prefix = [
        "prodex",
        "run",
        "--profile=main",
        "--no-auto-rotate",
        "--no-proxy",
        "resume",
    ]
    .map(|arg| STANDARD.encode(arg))
    .join(",");
    let cwd = STANDARD.encode(concat!(env!("CARGO_MANIFEST_DIR"), "/tests"));
    for (record, id) in records.iter().zip([&first, &first, &second]) {
        assert!(record.contains(&format!(":argv={prefix},{id}:cwd={cwd}:mac=")));
    }
    assert!(records[3].contains(":clear=1:mac="));

    // Shell exit codes for Ctrl+C, hangup and termination, respectively.
    for (code, expect_clear) in [("130", true), ("129", false), ("143", false)] {
        let exit = run_prodex_with_pty_prompt_answers(
            &fixture,
            &[
                "run",
                "--profile",
                "main",
                "--no-auto-rotate",
                "--skip-quota-check",
            ],
            &[("OSC7577_TOKEN", token), ("TEST_EXIT_CODE", code)],
            &[(&first, "\n")],
        );
        assert_eq!(exit.output.status.code(), Some(code.parse().unwrap()));
        assert_eq!(exit.tty_output.contains(":clear=1:mac="), expect_clear);
    }

    let remote = run_prodex_with_pty_prompt_answers(
        &fixture,
        &[
            "run",
            "--no-auto-rotate",
            "--skip-quota-check",
            "remote-control",
        ],
        &[("OSC7577_TOKEN", token)],
        &[],
    );
    assert!(remote.output.status.success(), "{:?}", remote.tty_output);
    assert!(!remote.tty_output.contains("\x1b]7577;"));
}

#[cfg(unix)]
#[test]
fn rex_resume_bare_launches_restore_selected_profile_and_reset_super_permissions() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let id = "01900000-0000-7000-8000-000000000001";
    let encoded = STANDARD.encode(id);
    for args in [&[][..], &["s"][..]] {
        let fixture = rex_fixture();
        let mut answers = Vec::new();
        let mut expected = vec!["prodex", "run", "--profile=second"];
        if args == ["s"] {
            answers.extend([
                ("Use Presidio for data safety?", "n"),
                ("Main-agent provider", "\r"),
                ("Use sub-agents?", "\r"),
            ]);
            expected.extend(["--ask-for-approval=on-request", "--sandbox=workspace-write"]);
        }
        answers.push((&encoded, "\n"));
        expected.extend(["resume", id]);
        let run = run_prodex_with_pty_prompt_answers(
            &fixture,
            args,
            &[
                ("OSC7577_TOKEN", "dummy-token-replace-me"),
                ("TEST_EXIT_CODE", "0"),
            ],
            &answers,
        );
        assert!(run.output.status.success(), "{:?}", run.tty_output);
        let argv = run
            .tty_output
            .split_once(":argv=")
            .unwrap()
            .1
            .split_once(":cwd=")
            .unwrap()
            .0;
        let decoded = argv
            .split(',')
            .map(|s| String::from_utf8(STANDARD.decode(s).unwrap()).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(decoded, expected);
        assert!(run.tty_output.contains(":clear=1:mac="));
    }
}
