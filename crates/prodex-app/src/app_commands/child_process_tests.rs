#[cfg(unix)]
use super::{
    configure_child_process_group, terminate_child_process_group_best_effort,
    terminate_child_process_tree,
};
use super::{dry_run_provider_args, join_thread_with_timeout};
use crate::profile_local_config::{
    PRODEX_OPENAI_COMPAT_PROVIDER_ID, write_profile_openai_compatible_base_url,
};
use crate::test_support::TestTempDir;
use std::ffi::OsString;
use std::fs;
#[cfg(unix)]
use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn dry_run_rejects_profile_url_secret_before_building_child_plan() {
    let temp = TestTempDir::new("dry-run-url-boundary");
    let root = temp.path();
    fs::write(
        root.join(".prodex-profile.toml"),
        "openai_compatible_base_url = 'https://user:dry-run-plan-secret-sentinel@example.test/v1'\n",
    )
    .unwrap();

    let error = dry_run_provider_args(root, &[]).unwrap_err().to_string();

    assert!(
        error.contains("no credentials, query, or fragment"),
        "{error}"
    );
    assert!(!error.contains("secret-sentinel"), "{error}");
}

#[test]
fn dry_run_provider_args_keep_explicit_context_for_compatible_profile() {
    let temp = TestTempDir::new("dry-run-compatible-context");
    let root = temp.path();
    let base_url = "https://example.com/v1";
    write_profile_openai_compatible_base_url(root, Some(base_url)).unwrap();
    let explicit = [
        "exec",
        "-c",
        "model_context_window=500000",
        "--config=model_auto_compact_token_limit=430000",
        "continue",
    ]
    .map(OsString::from);

    let args = dry_run_provider_args(root, &explicit).unwrap();

    assert!(args.ends_with(&explicit));
    assert_eq!(
        crate::codex_cli_config_override_value(
            &args,
            &format!("model_providers.{PRODEX_OPENAI_COMPAT_PROVIDER_ID}.base_url"),
        )
        .as_deref(),
        Some(base_url)
    );
}

#[cfg(unix)]
#[test]
fn generic_child_process_uses_private_process_group() {
    let mut command = Command::new("sh");
    command.args(["-c", "sleep 30"]);
    configure_child_process_group(&mut command, true);
    let mut child = command.spawn().expect("test child should spawn");
    let pid = child.id() as libc::pid_t;
    let process_group = unsafe { libc::getpgid(pid) };

    let _ = terminate_child_process_tree(&mut child, true);
    let _ = child.wait();

    assert_eq!(process_group, pid);
}

#[cfg(unix)]
#[test]
fn private_process_group_cleanup_survives_reaped_leader() {
    let pid_file = std::env::temp_dir().join(format!(
        "prodex-child-group-{}-{}.pid",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    let mut command = Command::new("sh");
    command.args([
        "-c",
        "sleep 30 & echo $! > \"$1\"; exit 0",
        "sh",
        pid_file.to_str().unwrap(),
    ]);
    configure_child_process_group(&mut command, true);
    let mut child = command.spawn().expect("test child should spawn");
    let shell_pid = child.id() as libc::pid_t;
    let status = child.wait().expect("test child should exit");
    let descendant_pid = fs::read_to_string(&pid_file)
        .expect("descendant pid should be written")
        .trim()
        .parse::<libc::pid_t>()
        .expect("descendant pid should be numeric");
    let descendant_group = unsafe { libc::getpgid(descendant_pid) };

    let group_signal_succeeded = terminate_child_process_group_best_effort(&child, true);
    let _ = fs::remove_file(pid_file);

    assert!(status.success());
    assert_eq!(descendant_group, shell_pid);
    assert!(
        group_signal_succeeded,
        "private process-group signal failed"
    );
}

#[cfg(unix)]
#[test]
fn interactive_child_keeps_inherited_process_group() {
    let parent_process_group = unsafe { libc::getpgrp() };
    let mut command = Command::new("sh");
    command.args(["-c", "sleep 30"]);
    configure_child_process_group(&mut command, false);
    let mut child = command.spawn().expect("test child should spawn");
    let process_group = unsafe { libc::getpgid(child.id() as libc::pid_t) };

    let _ = terminate_child_process_tree(&mut child, false);
    let _ = child.wait();

    assert_eq!(process_group, parent_process_group);
}

#[test]
fn sub_agent_child_inherits_the_launcher_process_group() {
    let _marker = crate::test_support::TestEnvVarGuard::set(crate::SUB_AGENT_RECURSION_MARKER, "1");

    assert!(!super::child_owns_private_process_group());
}

#[test]
fn thread_join_timeout_is_bounded() {
    let started = Instant::now();
    let worker = std::thread::spawn(|| std::thread::sleep(Duration::from_millis(100)));

    let error =
        join_thread_with_timeout(worker, Duration::from_millis(10), "test worker").unwrap_err();

    assert!(error.to_string().contains("did not stop"));
    assert!(started.elapsed() < Duration::from_secs(1));
}
