use std::thread;
use std::time::{Duration, Instant};

pub(crate) fn wait_for_poll<T, F>(
    label: &str,
    timeout: Duration,
    interval: Duration,
    mut poll: F,
) -> T
where
    F: FnMut() -> Option<T>,
{
    wait_for_poll_result(timeout, interval, || poll().ok_or(()))
        .unwrap_or_else(|()| panic!("timed out waiting for {label}"))
}

pub(crate) fn wait_for_poll_result<T, E>(
    timeout: Duration,
    interval: Duration,
    mut poll: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    let started_at = Instant::now();
    loop {
        match poll() {
            Ok(value) => return Ok(value),
            Err(error) if started_at.elapsed() >= timeout => return Err(error),
            Err(_) => thread::sleep(interval),
        }
    }
}
