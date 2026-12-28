use super::{Fixture, chatgpt_id_token};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub(crate) struct PtyRunOutput {
    pub(crate) output: Output,
    pub(crate) tty_output: String,
}

pub(crate) fn run_prodex_with_pty_prompt_answers(
    fixture: &Fixture,
    args: &[&str],
    extra_env: &[(&str, &str)],
    prompts_answers: &[(&str, &str)],
) -> PtyRunOutput {
    let (mut child, mut master) = spawn_prodex_with_pty(fixture, args, extra_env);
    let mut tty_output = String::new();
    for (prompt, answer) in prompts_answers {
        read_until_prompt(&mut master, prompt, &mut tty_output);
        master
            .write_all(answer.as_bytes())
            .expect("failed to write prompt answer to pty");
        master
            .flush()
            .expect("failed to flush prompt answer to pty");
    }

    let status = wait_for_pty_child(&mut child, &mut master, &mut tty_output);
    let output = empty_output(status);
    read_available(&mut master, &mut tty_output);
    PtyRunOutput { output, tty_output }
}

pub(crate) fn run_prodex_with_pty_until_prompt(
    fixture: &Fixture,
    args: &[&str],
    extra_env: &[(&str, &str)],
    prompt: &str,
) -> PtyRunOutput {
    let (mut child, mut master) = spawn_prodex_with_pty(fixture, args, extra_env);
    let mut tty_output = String::new();
    read_until_prompt(&mut master, prompt, &mut tty_output);
    if child
        .try_wait()
        .expect("failed to inspect prodex after prompt")
        .is_none()
    {
        terminate_pty_process_group(&mut child);
    }
    let status = wait_for_pty_child(&mut child, &mut master, &mut tty_output);
    let output = empty_output(status);
    read_available(&mut master, &mut tty_output);
    PtyRunOutput { output, tty_output }
}

fn spawn_prodex_with_pty(
    fixture: &Fixture,
    args: &[&str],
    extra_env: &[(&str, &str)],
) -> (Child, File) {
    let login_id_token = chatgpt_id_token("main@example.com");
    let (master, slave) = open_pty();
    let slave_file = unsafe { File::from_raw_fd(slave) };
    let stdin_slave = slave_file
        .try_clone()
        .expect("failed to clone pty slave for stdin");
    let stderr_slave = slave_file
        .try_clone()
        .expect("failed to clone pty slave for stderr");
    let stdout_slave = slave_file
        .try_clone()
        .expect("failed to clone pty slave for stdout");

    let mut command = Command::new(env!("CARGO_BIN_EXE_prodex"));
    command
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("PRODEX_HOME", &fixture.prodex_home)
        .env("PRODEX_SHARED_CODEX_HOME", &fixture.shared_codex_home)
        .env("PRODEX_CODEX_BIN", &fixture.codex_bin)
        .env("CODEX_CHATGPT_BASE_URL", &fixture.usage_base_url)
        .env("TEST_CODEX_LOG", &fixture.codex_log)
        .env("TEST_LOGIN_ID_TOKEN", login_id_token)
        .env("PRODEX_TEST_SKIP_BINARY_SHA256", "1")
        .env("PRODEX_RUNTIME_BROKER_READY_TIMEOUT_MS", "30000")
        .env("PRODEX_RUNTIME_BROKER_HEALTH_CONNECT_TIMEOUT_MS", "1500")
        .env("PRODEX_RUNTIME_BROKER_HEALTH_READ_TIMEOUT_MS", "3000")
        .env("PRODEX_RUNTIME_PROXY_HTTP_CONNECT_TIMEOUT_MS", "250")
        .env("PRODEX_RUNTIME_PROXY_STREAM_IDLE_TIMEOUT_MS", "250")
        .env("PRODEX_RUNTIME_PROXY_WEBSOCKET_CONNECT_TIMEOUT_MS", "250")
        .envs(extra_env.iter().copied())
        .args(args)
        .stdin(Stdio::from(stdin_slave))
        .stdout(Stdio::from(stdout_slave))
        .stderr(Stdio::from(stderr_slave));
    // SAFETY: `setsid` is async-signal-safe and does not access parent-process memory.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command
        .spawn()
        .expect("failed to spawn prodex with detached pty");
    drop(slave_file);
    (child, master)
}

fn empty_output(status: ExitStatus) -> Output {
    Output {
        status,
        stdout: Vec::new(),
        stderr: Vec::new(),
    }
}

fn wait_for_pty_child(child: &mut Child, master: &mut File, output: &mut String) -> ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        read_available(master, output);
        if let Some(status) = child
            .try_wait()
            .expect("failed to inspect prodex while draining pty")
        {
            return status;
        }
        if Instant::now() >= deadline {
            terminate_pty_process_group(child);
            panic!("timed out waiting for prodex exit; output was {output:?}");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn terminate_pty_process_group(child: &mut Child) {
    #[cfg(unix)]
    {
        let pid = child.id() as libc::pid_t;
        if pid > 0 {
            // SAFETY: the PTY child creates its own session and process group in pre_exec.
            let _ = unsafe { libc::kill(-pid, libc::SIGKILL) };
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn open_pty() -> (File, RawFd) {
    let mut master = -1;
    let mut slave = -1;
    let mut size = libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let result = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut size,
        )
    };
    assert_eq!(result, 0, "openpty failed");
    set_nonblocking(master);
    let master = unsafe { File::from_raw_fd(master) };
    (master, slave)
}

fn set_nonblocking(fd: RawFd) {
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    assert!(flags >= 0, "fcntl F_GETFL failed");
    let result = unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) };
    assert_eq!(result, 0, "fcntl F_SETFL O_NONBLOCK failed");
}

fn read_until_prompt(master: &mut File, prompt: &str, output: &mut String) {
    let start = output.len();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut buffer = [0; 256];
    while Instant::now() < deadline {
        match master.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                append_pty_output(master, output, &buffer[..count]);
                if output[start..].contains(prompt) {
                    return;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                panic!(
                    "failed to read pty output before prompt {prompt:?}: {err}; output was {output:?}"
                )
            }
        }
    }
    panic!("timed out waiting for prompt {prompt:?}; output was {output:?}");
}

fn read_available(master: &mut File, output: &mut String) {
    let mut buffer = [0; 1024];
    loop {
        match master.read(&mut buffer) {
            Ok(0) => return,
            Ok(count) => append_pty_output(master, output, &buffer[..count]),
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => return,
            Err(_) => return,
        }
    }
}

fn append_pty_output(master: &mut File, output: &mut String, bytes: &[u8]) {
    let start = output.len().saturating_sub(3);
    output.push_str(&String::from_utf8_lossy(bytes));
    let query_count = output.as_bytes()[start..]
        .windows(4)
        .filter(|query| *query == b"\x1b[6n")
        .count();
    for _ in 0..query_count {
        master
            .write_all(b"\x1b[1;1R")
            .expect("failed to reply to terminal cursor-position query");
    }
}
