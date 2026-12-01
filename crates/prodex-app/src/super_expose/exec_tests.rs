use super::{
    CapturedOutput, EXEC_MAX_OUTPUT_BYTES, EXEC_MAX_STDIN_BYTES, EXEC_MAX_TIMEOUT_MS,
    exec_log_command_preview, execute_tool, execute_tool_with_optional_tools, parse_request,
    render_output,
};
use crate::super_expose::optional_tools::ExposeOptionalTools;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::Duration;

fn run(arguments: Value, cwd: &Path) -> Value {
    execute_tool(&arguments, &Arc::new(AtomicBool::new(false)), cwd).unwrap()
}

#[cfg(unix)]
fn shell(script: &str) -> (String, Vec<String>) {
    ("sh".to_string(), vec!["-c".to_string(), script.to_string()])
}

#[cfg(windows)]
fn shell(script: &str) -> (String, Vec<String>) {
    (
        "cmd.exe".to_string(),
        vec!["/C".to_string(), script.to_string()],
    )
}

#[test]
fn direct_command_returns_bounded_structured_result() {
    let (program, args) = shell(if cfg!(windows) {
        "echo direct"
    } else {
        "printf direct"
    });
    let result = run(json!({"program": program, "args": args}), Path::new("."));
    assert_eq!(result["status"], "completed");
    assert_eq!(result["success"], true);
    assert_eq!(result["exit_code"], 0);
    assert_eq!(result["arg_count"], 2);
    assert_eq!(
        result["stdout"],
        "direct\n".replace("\n", if cfg!(windows) { "\r\n" } else { "" })
    );
}

#[test]
fn python_execution_is_covered_when_python_is_available() {
    let program = if cfg!(windows) { "python" } else { "python3" };
    if Command::new(program).arg("--version").status().is_err() {
        return;
    }
    let result = run(
        json!({"program": program, "args": ["-c", "print('python-ok')"]}),
        Path::new("."),
    );
    assert_eq!(result["success"], true);
    assert_eq!(
        result["stdout"].as_str().unwrap().replace("\r\n", "\n"),
        "python-ok\n"
    );
}

#[test]
fn validated_optional_command_alias_executes_with_capability_environment() {
    let (program, args) = shell(if cfg!(windows) {
        "echo alias-ok & echo %PRODEX_EXPOSE_OPTIONAL_TOOLS%"
    } else {
        r#"printf 'alias-ok\n%s\n' "$PRODEX_EXPOSE_OPTIONAL_TOOLS""#
    });
    let optional_tools = ExposeOptionalTools::with_tool_for_tests(
        prodex_optional_tools::OptionalToolId::Rtk,
        Some(std::path::PathBuf::from(program)),
        std::path::PathBuf::from("prodex"),
    );
    let result = execute_tool_with_optional_tools(
        &json!({"program": "optional:rtk", "args": args}),
        &Arc::new(AtomicBool::new(false)),
        Path::new("."),
        &optional_tools,
    )
    .unwrap();
    assert_eq!(result["success"], true);
    assert_eq!(result["optional_tool"], "rtk");
    assert_eq!(result["available_optional_tools"], json!(["rtk"]));
    let stdout = result["stdout"].as_str().unwrap().replace("\r\n", "\n");
    assert!(stdout.contains("alias-ok"));
    assert!(stdout.contains("rtk"));
}

#[test]
fn nonzero_exit_is_returned_without_losing_output() {
    let (program, args) = shell(if cfg!(windows) {
        "echo failed & echo failed 1>&2 & exit /b 7"
    } else {
        "printf failed; printf failed >&2; exit 7"
    });
    let result = run(json!({"program": program, "args": args}), Path::new("."));
    assert_eq!(result["status"], "completed");
    assert_eq!(result["success"], false);
    assert_eq!(result["exit_code"], 7);
    assert!(result["stdout"].as_str().unwrap().contains("failed"));
    assert!(result["stderr"].as_str().unwrap().contains("failed"));
}

#[test]
fn cwd_and_environment_overrides_reach_the_direct_child() {
    let root = std::env::temp_dir().join(format!("prodex-super-exec-cwd-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let (program, args) = shell(if cfg!(windows) {
        "cd & echo %PRODEX_EXEC_TEST%"
    } else {
        "pwd; printf %s \"$PRODEX_EXEC_TEST\""
    });
    let result = run(
        json!({"program": program, "args": args, "cwd": root, "env": {"PRODEX_EXEC_TEST": "env-ok"}}),
        Path::new("."),
    );
    assert_eq!(result["success"], true);
    assert!(result["stdout"].as_str().unwrap().contains("env-ok"));
    assert!(
        result["stdout"]
            .as_str()
            .unwrap()
            .contains(&root.to_string_lossy().to_string())
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn stdin_is_written_and_closed() {
    let result = run(
        json!({"program": "sh", "args": ["-c", "cat"], "stdin": "stdin-ok"}),
        Path::new("."),
    );
    assert_eq!(result["success"], true);
    assert_eq!(result["stdout"], "stdin-ok");
}

#[cfg(unix)]
#[test]
fn timeout_kills_the_process_group() {
    let root =
        std::env::temp_dir().join(format!("prodex-super-exec-timeout-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let pid_file = root.join("child.pid");
    let result = run(
        json!({
            "program": "sh",
            "args": ["-c", "sleep 30 & echo $! > \"$1\"; wait", "sh", pid_file],
            "timeout_ms": 50
        }),
        &root,
    );
    assert_eq!(result["status"], "timed_out");
    assert_eq!(result["termination"], "timeout");
    let child_pid = fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse::<i32>()
        .unwrap();
    for _ in 0..100 {
        if unsafe { libc::kill(child_pid, 0) } != 0 {
            fs::remove_dir_all(root).unwrap();
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("timed-out child process survived process-group cleanup: {child_pid}");
}

#[test]
fn output_is_redacted_and_bounded() {
    let program = if cfg!(windows) { "python" } else { "python3" };
    if Command::new(program).arg("--version").status().is_err() {
        return;
    }
    let result = run(
        json!({"program": program, "args": ["-c", "print('Authorization: Bearer fixture-exec-token ' + 'x' * 300000, end='')"]}),
        Path::new("."),
    );
    assert_eq!(result["success"], true);
    assert_eq!(result["stdout_truncated"], true);
    let stdout = result["stdout"].as_str().unwrap();
    assert!(stdout.len() <= EXEC_MAX_OUTPUT_BYTES);
    assert!(stdout.contains("Bearer <redacted>"));
    assert!(!stdout.contains("fixture-exec-token"));
}

#[test]
fn invalid_requests_and_no_session_dependency_fail_or_succeed_locally() {
    assert!(
        execute_tool(
            &json!({}),
            &Arc::new(AtomicBool::new(false)),
            Path::new(".")
        )
        .is_err()
    );
    let result = run(
        json!({"program": "echo", "args": ["standalone"]}),
        Path::new("."),
    );
    assert_eq!(result["success"], true);
    assert!(result.get("run_id").is_none());
    assert!(result.get("thread_id").is_none());
}

#[test]
fn exec_log_preview_shows_command_without_secret_flag_values() {
    let optional_tools = ExposeOptionalTools::empty_for_tests();
    let request = parse_request(
        &json!({
            "program": "sh",
            "args": [
                "-c", "echo visible", "--api-key", "secret-value", "--token=another-secret",
                "--api-key=", "-H", "fixture header", "proxy-user", "fixture credential"
            ]
        }),
        Path::new("."),
        &optional_tools,
    )
    .unwrap();
    let preview = exec_log_command_preview(&request);
    assert!(preview.contains("sh"));
    assert!(preview.contains("echo visible"));
    assert!(preview.contains("--api-key <redacted>"));
    assert!(preview.contains("--token=<redacted>"));
    assert!(preview.contains("--api-key=<redacted>"));
    assert!(preview.contains("-H <redacted>"));
    assert!(preview.contains(" proxy-user <redacted>"));
    assert!(!preview.contains("secret-value"));
    assert!(!preview.contains("another-secret"));
    assert!(!preview.contains("fixture header"));
    assert!(!preview.contains("fixture credential"));
}

#[test]
fn exec_request_validation_preserves_bounds_and_error_order() {
    let optional_tools = ExposeOptionalTools::empty_for_tests();
    let parse_error =
        |arguments: Value| match parse_request(&arguments, Path::new("."), &optional_tools) {
            Ok(_) => panic!("request should be rejected"),
            Err(error) => error,
        };

    assert_eq!(
        parse_error(json!({"program": ""})),
        "program is empty, contains control characters, or is too large"
    );
    assert_eq!(
        parse_error(json!({"program": "bad\u{0085}program"})),
        "program is empty, contains control characters, or is too large"
    );
    assert_eq!(
        parse_error(json!({"program": "sh", "args": [42]})),
        "args must contain only strings"
    );
    assert_eq!(
        parse_error(json!({
            "program": "sh",
            "args": std::iter::repeat_n("x", 257).collect::<Vec<_>>()
        })),
        "args must contain at most 256 items"
    );
    assert_eq!(
        parse_error(json!({
            "program": "sh",
            "args": ["x".repeat(16 * 1024 + 1)]
        })),
        "argument contains NUL or is too large"
    );
    let mut oversized_total_args =
        std::iter::repeat_n("x".repeat(16 * 1024), 16).collect::<Vec<_>>();
    oversized_total_args.push("x".to_string());
    assert_eq!(
        parse_error(json!({
            "program": "sh",
            "args": oversized_total_args
        })),
        "total argument bytes must be at most 262144"
    );
    assert_eq!(
        parse_error(json!({"program": "sh", "cwd": ""})),
        "cwd is empty, contains control characters, or is too large"
    );
    assert_eq!(
        parse_error(json!({
            "program": "sh",
            "env": {"BAD=KEY": 42}
        })),
        "env key is empty, contains '=', control characters, or is too large"
    );
    assert_eq!(
        parse_error(json!({
            "program": "sh",
            "env": {"GOOD": 42}
        })),
        "env values must be strings"
    );
    assert_eq!(
        parse_error(json!({
            "program": "sh",
            "env": {"GOOD": "bad\0value"}
        })),
        "env value for GOOD is too large or contains NUL"
    );
    assert_eq!(
        parse_error(json!({"program": "sh", "stdin": "x".repeat(EXEC_MAX_STDIN_BYTES + 1)})),
        "stdin must be at most 262144 bytes"
    );
    assert_eq!(
        parse_error(json!({"program": "sh", "timeout_ms": 0})),
        "timeout_ms must be between 1 and 120000"
    );
    assert_eq!(
        parse_error(json!({"program": "sh", "timeout_ms": EXEC_MAX_TIMEOUT_MS + 1})),
        "timeout_ms must be between 1 and 120000"
    );
}
#[test]
fn shared_text_cut_preserves_exec_output_at_multibyte_cap() {
    let bytes = format!("{}🦀tail", "x".repeat(EXEC_MAX_OUTPUT_BYTES - 1)).into_bytes();
    let (text, truncated) = render_output(CapturedOutput {
        bytes,
        truncated: false,
    });
    assert_eq!(text, "x".repeat(EXEC_MAX_OUTPUT_BYTES - 1));
    assert!(truncated);
}
