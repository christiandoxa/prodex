use anyhow::{Context, Result};
use std::io::{self, Read};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
#[cfg(any(unix, windows))]
use std::sync::atomic::{AtomicUsize, Ordering};

const COMMAND_PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const COMMAND_PROBE_OUTPUT_MAX_BYTES: usize = 1024 * 1024;

#[cfg(any(unix, windows))]
static INTERACTIVE_SIGINT_COUNT: AtomicUsize = AtomicUsize::new(0);

#[cfg(unix)]
extern "C" fn interactive_sigint_handler(_signal: libc::c_int) {
    INTERACTIVE_SIGINT_COUNT.fetch_add(1, Ordering::Relaxed);
}

#[cfg(windows)]
unsafe extern "system" fn interactive_sigint_handler(control: u32) -> windows_sys::core::BOOL {
    if control == windows_sys::Win32::System::Console::CTRL_C_EVENT {
        INTERACTIVE_SIGINT_COUNT.fetch_add(1, Ordering::Relaxed);
        1
    } else {
        0
    }
}

#[cfg(unix)]
pub(crate) struct InteractiveSigintGuard {
    previous: libc::sigaction,
}

#[cfg(unix)]
impl InteractiveSigintGuard {
    pub(crate) fn install() -> io::Result<Self> {
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        let mut previous: libc::sigaction = unsafe { std::mem::zeroed() };
        let empty_mask_result = unsafe { libc::sigemptyset(&mut action.sa_mask) };
        if empty_mask_result != 0 {
            return Err(io::Error::last_os_error());
        }
        action.sa_sigaction = interactive_sigint_handler as *const () as usize;
        if unsafe { libc::sigaction(libc::SIGINT, &action, &mut previous) } != 0 {
            return Err(io::Error::last_os_error());
        }
        INTERACTIVE_SIGINT_COUNT.store(0, Ordering::Relaxed);
        Ok(Self { previous })
    }

    pub(crate) fn count() -> usize {
        INTERACTIVE_SIGINT_COUNT.load(Ordering::Relaxed)
    }
}

#[cfg(unix)]
impl Drop for InteractiveSigintGuard {
    fn drop(&mut self) {
        let _ = unsafe { libc::sigaction(libc::SIGINT, &self.previous, std::ptr::null_mut()) };
        INTERACTIVE_SIGINT_COUNT.store(0, Ordering::Relaxed);
    }
}

#[cfg(windows)]
pub(crate) struct InteractiveSigintGuard;

#[cfg(windows)]
impl InteractiveSigintGuard {
    pub(crate) fn install() -> io::Result<Self> {
        let installed = unsafe {
            windows_sys::Win32::System::Console::SetConsoleCtrlHandler(
                Some(interactive_sigint_handler),
                1,
            )
        };
        if installed == 0 {
            return Err(io::Error::last_os_error());
        }
        INTERACTIVE_SIGINT_COUNT.store(0, Ordering::Relaxed);
        Ok(Self)
    }

    pub(crate) fn count() -> usize {
        INTERACTIVE_SIGINT_COUNT.load(Ordering::Relaxed)
    }
}

#[cfg(windows)]
impl Drop for InteractiveSigintGuard {
    fn drop(&mut self) {
        let _ = unsafe {
            windows_sys::Win32::System::Console::SetConsoleCtrlHandler(
                Some(interactive_sigint_handler),
                0,
            )
        };
        INTERACTIVE_SIGINT_COUNT.store(0, Ordering::Relaxed);
    }
}

#[cfg(unix)]
pub(crate) fn reset_child_sigint_handler(command: &mut Command) {
    use std::os::unix::process::CommandExt;

    unsafe {
        command.pre_exec(|| {
            let mut action: libc::sigaction = std::mem::zeroed();
            if libc::sigemptyset(&mut action.sa_mask) != 0 {
                return Err(io::Error::last_os_error());
            }
            action.sa_sigaction = libc::SIG_DFL;
            if libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut()) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

pub(crate) fn configure_child_process_group(command: &mut Command, _private_process_group: bool) {
    // A probe or tool must never register a replacement for the owning TUI.
    command.env_remove("OSC7577_TOKEN");
    #[cfg(unix)]
    if _private_process_group {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
}

/// Arrange for a directly owned child to receive a termination signal when this
/// process dies unexpectedly on Linux. Other platforms retain their existing
/// process-tree cleanup behavior.
pub(crate) fn configure_child_parent_death(command: &mut Command) {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;

        let parent_pid = unsafe { libc::getpid() };
        // SAFETY: the closure uses only async-signal-safe libc calls before exec.
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM, 0, 0, 0) != 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::getppid() != parent_pid {
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "parent exited before child startup",
                    ));
                }
                Ok(())
            });
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = command;
}

pub(crate) fn terminate_child_process_group_best_effort(
    _child: &Child,
    _private_process_group: bool,
) -> bool {
    #[cfg(unix)]
    if _private_process_group {
        return signal_child_process_group(_child, libc::SIGKILL).is_ok();
    }
    false
}

#[cfg(unix)]
fn signal_child_process_group(child: &Child, signal: libc::c_int) -> io::Result<()> {
    let pid = child.id() as libc::pid_t;
    if pid <= 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "child process id must be positive",
        ));
    }
    if unsafe { libc::kill(-pid, signal) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(unix)]
pub(crate) fn terminate_child_gracefully(
    child: &mut Child,
    private_process_group: bool,
) -> io::Result<()> {
    if (private_process_group && signal_child_process_group(child, libc::SIGTERM).is_ok())
        || child.try_wait()?.is_some()
    {
        return Ok(());
    }
    // Interactive launchers share the terminal's process group. Signal only
    // our owned launcher, allowing npm's SIGTERM handler to stop and await its
    // native TUI before the companion/socket/overlay is removed. Child::kill
    // sends SIGKILL and bypasses that handler, orphaning the old TUI. The
    // caller retains its bounded deadline and force-kill escalation.
    let pid = child.id() as libc::pid_t;
    if pid <= 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid child process id",
        ));
    }
    // SAFETY: the unreaped Child owns this positive PID; never target the
    // inherited terminal process group or another session's processes.
    if unsafe { libc::kill(pid, libc::SIGTERM) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub(crate) fn terminate_child_process_tree(
    child: &mut Child,
    _private_process_group: bool,
) -> io::Result<()> {
    #[cfg(unix)]
    {
        if (_private_process_group && signal_child_process_group(child, libc::SIGKILL).is_ok())
            || child.try_wait()?.is_some()
        {
            return Ok(());
        }
    }
    #[cfg(windows)]
    {
        let status = Command::new("taskkill")
            .env_remove("CONTROL_PLANE_API_KEY")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if status.success() || child.try_wait()?.is_some() {
            return Ok(());
        }
    }
    child.kill()
}

pub(crate) fn command_output_with_timeout(
    command: &mut Command,
    timeout: Duration,
    max_output_bytes: usize,
    label: &str,
) -> Result<Output> {
    Ok(command_output_with_timeout_matching_stdout_line(
        command,
        timeout,
        max_output_bytes,
        label,
        None,
    )?
    .output)
}

#[derive(Debug)]
pub(crate) struct ObservedCommandOutput {
    pub(crate) output: Output,
    pub(crate) first_stdout_match_latency: Option<Duration>,
}

pub(crate) fn command_output_with_timeout_matching_stdout_line(
    command: &mut Command,
    timeout: Duration,
    max_output_bytes: usize,
    label: &str,
    stdout_match: Option<fn(&[u8]) -> bool>,
) -> Result<ObservedCommandOutput> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_child_process_group(command, true);
    configure_child_parent_death(command);
    let started = Instant::now();
    let mut child = command
        .spawn()
        .with_context(|| format!("failed to start {label}"))?;
    #[cfg(windows)]
    let child_job = assign_kill_on_close_job(child.as_handle()).ok();
    let stdout = child.stdout.take().context("failed to capture stdout")?;
    let stderr = child.stderr.take().context("failed to capture stderr")?;
    let stdout_reader = bounded_output_reader(stdout, max_output_bytes, started, stdout_match);
    let stderr_reader = bounded_output_reader(stderr, max_output_bytes, started, None);
    let deadline = Instant::now() + timeout;
    let status = match wait_for_child(&mut child, deadline, label) {
        Ok(status) => status,
        Err(error) => {
            #[cfg(windows)]
            drop(child_job);
            return Err(error);
        }
    };
    #[cfg(windows)]
    drop(child_job);
    let (stdout, first_stdout_match_latency) =
        join_bounded_output_reader(stdout_reader, &mut child, label)?;
    let (stderr, _) = join_bounded_output_reader(stderr_reader, &mut child, label)?;
    if stdout.len() > max_output_bytes || stderr.len() > max_output_bytes {
        anyhow::bail!("{label} output exceeded the limit");
    }
    Ok(ObservedCommandOutput {
        output: Output {
            status,
            stdout,
            stderr,
        },
        first_stdout_match_latency,
    })
}

fn wait_for_child(
    child: &mut Child,
    deadline: Instant,
    label: &str,
) -> Result<std::process::ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = terminate_child_process_tree(child, true);
                let _ = child.wait();
                anyhow::bail!("{label} timed out");
            }
            Err(error) => {
                let _ = terminate_child_process_tree(child, true);
                let _ = child.wait();
                return Err(error).with_context(|| format!("failed to poll {label}"));
            }
        }
    }
}

#[cfg(windows)]
pub(crate) fn assign_kill_on_close_job(child: BorrowedHandle<'_>) -> io::Result<OwnedHandle> {
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    // SAFETY: Null attributes and name request an unnamed job with default security.
    let raw_job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if raw_job.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: The successful call transferred a fresh job handle to this process.
    let job = unsafe { OwnedHandle::from_raw_handle(raw_job) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: The live job and initialized limits buffer match the information class.
    let configured = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
    } != 0;
    if !configured {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: Both handles are valid for the duration of the call.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

pub(crate) fn command_probe_output(command: &mut Command, label: &str) -> Result<Output> {
    command_output_with_timeout(
        command,
        COMMAND_PROBE_TIMEOUT,
        COMMAND_PROBE_OUTPUT_MAX_BYTES,
        label,
    )
}

pub(crate) fn join_thread_with_timeout<T>(
    thread: thread::JoinHandle<T>,
    timeout: Duration,
    label: &str,
) -> Result<T> {
    let deadline = Instant::now() + timeout;
    while !thread.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    if !thread.is_finished() {
        anyhow::bail!("{label} did not stop");
    }
    thread
        .join()
        .map_err(|_| anyhow::anyhow!("{label} thread panicked"))
}

fn bounded_output_reader(
    mut reader: impl Read + Send + 'static,
    max_output_bytes: usize,
    started: Instant,
    mut line_match: Option<fn(&[u8]) -> bool>,
) -> thread::JoinHandle<io::Result<(Vec<u8>, Option<Duration>)>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut first_match = None;
        let mut line_start = 0;
        let mut limited = reader
            .by_ref()
            .take(max_output_bytes.saturating_add(1) as u64);
        let mut chunk = [0_u8; 8192];
        loop {
            let read = limited.read(&mut chunk)?;
            if read == 0 {
                break;
            }
            let chunk_start = bytes.len();
            bytes.extend_from_slice(&chunk[..read]);
            if let Some(matches) = line_match {
                for (offset, &byte) in chunk[..read].iter().enumerate() {
                    if byte != b'\n' {
                        continue;
                    }
                    let line_end = chunk_start + offset;
                    if matches(&bytes[line_start..line_end]) {
                        first_match = Some(started.elapsed());
                        line_match = None;
                        break;
                    }
                    line_start = line_end + 1;
                }
            }
        }
        if line_start < bytes.len()
            && line_match.is_some_and(|matches| matches(&bytes[line_start..]))
        {
            first_match = Some(started.elapsed());
        }
        Ok((bytes, first_match))
    })
}

pub(crate) fn join_bounded_output_reader<T>(
    reader: thread::JoinHandle<io::Result<T>>,
    child: &mut Child,
    label: &str,
) -> Result<T> {
    let deadline = Instant::now() + Duration::from_millis(250);
    while !reader.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    if !reader.is_finished() {
        let _ = terminate_child_process_tree(child, true);
        let deadline = Instant::now() + Duration::from_millis(250);
        while !reader.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
    }
    if !reader.is_finished() {
        anyhow::bail!("{label} output did not close");
    }
    reader
        .join()
        .map_err(|_| anyhow::anyhow!("{label} output reader panicked"))?
        .with_context(|| format!("failed to read {label} output"))
}

#[cfg(windows)]
fn graceful_taskkill_command(child_id: u32) -> Command {
    let mut command = Command::new("taskkill");
    command
        .env_remove("CONTROL_PLANE_API_KEY")
        .args(["/PID", &child_id.to_string(), "/T"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[cfg(windows)]
pub(crate) fn terminate_child_gracefully(
    child: &mut Child,
    _private_process_group: bool,
) -> io::Result<()> {
    let status = graceful_taskkill_command(child.id()).status()?;
    if status.success() || child.try_wait()?.is_some() {
        Ok(())
    } else {
        child.kill()
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::graceful_taskkill_command;
    use std::ffi::OsStr;

    #[test]
    fn graceful_taskkill_removes_control_plane_api_key() {
        assert!(
            graceful_taskkill_command(123)
                .get_envs()
                .any(|(key, value)| key == OsStr::new("CONTROL_PLANE_API_KEY") && value.is_none())
        );
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn terminate_child_gracefully(
    child: &mut Child,
    _private_process_group: bool,
) -> io::Result<()> {
    child.kill()
}

#[cfg(test)]
mod child_output_line_tests {
    use super::*;

    struct FragmentedReader {
        bytes: Vec<u8>,
        offset: usize,
        chunk_size: usize,
    }

    impl Read for FragmentedReader {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.offset == self.bytes.len() {
                return Ok(0);
            }
            let end = self
                .offset
                .saturating_add(self.chunk_size)
                .min(self.bytes.len())
                .min(self.offset + buffer.len());
            let count = end - self.offset;
            buffer[..count].copy_from_slice(&self.bytes[self.offset..end]);
            self.offset = end;
            Ok(count)
        }
    }

    fn matches_ready(line: &[u8]) -> bool {
        line == b"STATUS:ready"
    }

    fn fragmented_reader(bytes: &[u8], chunk_size: usize) -> FragmentedReader {
        FragmentedReader {
            bytes: bytes.to_vec(),
            offset: 0,
            chunk_size,
        }
    }

    #[test]
    fn child_output_lines_detect_first_match_across_fragmented_binary_reads() {
        for step in [1, 2, 3, 8192] {
            let bytes = b"noise\n\xff\xfe\nSTATUS:ready\nSTATUS:ready\nend";
            let handle = bounded_output_reader(
                fragmented_reader(bytes, step),
                1024,
                Instant::now(),
                Some(matches_ready),
            );
            let (observed, first_match) = handle.join().unwrap().unwrap();
            assert_eq!(observed, bytes);
            assert!(
                first_match.is_some(),
                "first complete match lost for chunk size {step}"
            );
        }
        let bytes = b"noise\nSTATUS:ready";
        let handle = bounded_output_reader(
            fragmented_reader(bytes, 2),
            1024,
            Instant::now(),
            Some(matches_ready),
        );
        let (observed, first_match) = handle.join().unwrap().unwrap();
        assert_eq!(observed, bytes);
        assert!(
            first_match.is_some(),
            "EOF partial line should still be inspected"
        );
    }

    #[test]
    fn child_output_lines_preserve_bounded_reads_and_nonmatches() {
        let bytes = b"plain\ntext\nSTATUS:ready\n";
        let limited = bounded_output_reader(
            fragmented_reader(bytes, 1),
            8,
            Instant::now(),
            Some(matches_ready),
        );
        let (observed, first_match) = limited.join().unwrap().unwrap();
        assert_eq!(observed, &bytes[..9]);
        assert!(first_match.is_none());

        let empty = bounded_output_reader(
            fragmented_reader(b"", 5),
            1024,
            Instant::now(),
            Some(matches_ready),
        );
        assert_eq!(empty.join().unwrap().unwrap().0, b"");
        let no_match = bounded_output_reader(
            fragmented_reader(b"ordinary\n\r\nbinary\xff", 7),
            1024,
            Instant::now(),
            Some(matches_ready),
        );
        assert!(no_match.join().unwrap().unwrap().1.is_none());
    }
}
