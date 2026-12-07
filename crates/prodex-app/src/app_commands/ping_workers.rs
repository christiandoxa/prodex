use anyhow::{Context, Result};
use std::collections::VecDeque;
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use super::{PingOutput, PingProbeOptions, PingResult, PingTarget, probe_ping_target};

pub(super) fn probe_ping_worker(
    queue: &Mutex<VecDeque<PingTarget>>,
    sender: mpsc::SyncSender<PingResult>,
    options: &PingProbeOptions,
) {
    loop {
        let target = queue.lock().ok().and_then(|mut queue| queue.pop_front());
        let Some(target) = target else {
            return;
        };
        let result = probe_ping_target(target, options);
        if sender.send(result).is_err() {
            return;
        }
    }
}

pub(super) fn collect_ping_results(
    receiver: &mpsc::Receiver<PingResult>,
    target_count: usize,
    output: &mut PingOutput,
) -> Result<Vec<PingResult>> {
    let mut results = Vec::with_capacity(target_count);
    while results.len() < target_count {
        let result = match output {
            PingOutput::Tui(tui) => match receiver.recv_timeout(Duration::from_millis(250)) {
                Ok(result) => Some(result),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    tui.draw(false)?;
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => None,
            },
            _ => receiver.recv().ok(),
        }
        .context("OpenAI application ping worker stopped unexpectedly")?;
        output.record(&result)?;
        results.push(result);
    }
    Ok(results)
}
