use super::*;
use std::io::{self, BufRead, BufReader, Read};
#[cfg(windows)]
use std::os::windows::io::AsHandle;

pub(super) fn prune_terminal_runs(runs: &mut BTreeMap<String, RunRecord>) {
    let mut completed = runs
        .iter()
        .filter(|(_, run)| run.state.terminal())
        .map(|(id, run)| {
            (
                run.finished_at.unwrap_or(run.created_at),
                run.created_at,
                id,
            )
        })
        .collect::<Vec<_>>();
    let excess = completed.len().saturating_sub(MAX_TERMINAL_RUNS);
    if excess == 0 {
        return;
    }
    completed.sort_unstable();
    let evicted = completed
        .into_iter()
        .take(excess)
        .map(|(_, _, id)| id.clone())
        .collect::<Vec<_>>();
    for id in evicted {
        runs.remove(&id);
    }
}

pub(super) struct SpawnedChildPipes {
    pub(super) stdout: Option<ChildStdout>,
    pub(super) stderr: Option<ChildStderr>,
    pub(super) stdin: Option<ChildStdin>,
    #[cfg(windows)]
    pub(super) job: Option<std::os::windows::io::OwnedHandle>,
}

pub(super) fn spawn_registered_child(
    mut command: Command,
    child_slot: &Arc<Mutex<Option<Child>>>,
) -> std::result::Result<SpawnedChildPipes, String> {
    let mut child = command.spawn().map_err(|error| format!("spawn: {error}"))?;
    #[cfg(windows)]
    let job = crate::assign_kill_on_close_job(child.as_handle()).ok();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdin = child.stdin.take();
    let Ok(mut slot) = child_slot.lock() else {
        let _ = terminate_child_process_tree(&mut child, true);
        return Err("child state unavailable".to_string());
    };
    *slot = Some(child);
    Ok(SpawnedChildPipes {
        stdout,
        stderr,
        stdin,
        #[cfg(windows)]
        job,
    })
}

pub(super) fn spawn_child_readers(
    manager: &RunManager,
    run_id: &str,
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
) -> Vec<thread::JoinHandle<io::Result<()>>> {
    [
        stdout.map(|reader| {
            spawn_reader(
                manager.worker_handle(),
                run_id.to_string(),
                reader,
                "stdout",
            )
        }),
        stderr.map(|reader| {
            spawn_reader(
                manager.worker_handle(),
                run_id.to_string(),
                reader,
                "stderr",
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub(super) fn write_child_task(mut stdin: Option<ChildStdin>, task: &str, cancel: &AtomicBool) {
    if cancel.load(Ordering::SeqCst) {
        return;
    }
    let Some(mut stdin) = stdin.take() else {
        return;
    };
    if stdin.write_all(task.as_bytes()).is_err() || stdin.flush().is_err() {
        cancel.store(true, Ordering::SeqCst);
    }
}

pub(super) fn poll_child_status(
    child_slot: &Arc<Mutex<Option<Child>>>,
    cancel: &AtomicBool,
) -> Option<ExitStatus> {
    loop {
        if cancel.load(Ordering::SeqCst) {
            terminate_registered_child(child_slot);
        }
        let polled = child_slot
            .lock()
            .ok()
            .and_then(|mut slot| slot.as_mut().map(Child::try_wait));
        match polled {
            Some(Ok(Some(status))) => return Some(status),
            Some(Ok(None)) => thread::sleep(Duration::from_millis(25)),
            Some(Err(_)) | None => return None,
        }
    }
}

pub(super) fn terminate_registered_child(child_slot: &Arc<Mutex<Option<Child>>>) {
    if let Ok(mut slot) = child_slot.lock()
        && let Some(child) = slot.as_mut()
    {
        let _ = terminate_child_process_tree(child, true);
    }
}

pub(super) fn join_child_readers(
    readers: Vec<thread::JoinHandle<io::Result<()>>>,
    child_slot: &Mutex<Option<Child>>,
) -> bool {
    let Some(mut child) = child_slot.lock().ok().and_then(|mut slot| slot.take()) else {
        return false;
    };
    let mut complete = true;
    for reader in readers {
        complete &= crate::join_bounded_output_reader(reader, &mut child, "expose run").is_ok();
    }
    complete
}

pub(super) fn apply_run_terminal_state(
    record: &mut RunRecord,
    cancelled: bool,
    status: Option<ExitStatus>,
) {
    if cancelled {
        record.state = RunState::Cancelled;
        return;
    }
    let Some(status) = status else {
        record.state = RunState::StartFailed;
        return;
    };
    record.exit_status = status.code();
    record.state = if status.success() {
        RunState::Succeeded
    } else {
        RunState::Failed
    };
}

pub(super) fn spawn_reader(
    manager: RunManager,
    run_id: String,
    reader: impl Read + Send + 'static,
    event_type: &'static str,
) -> thread::JoinHandle<io::Result<()>> {
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut line = Vec::new();
        loop {
            line.clear();
            // Redact a complete line so pipe reads cannot split tokens or UTF-8 characters.
            let read = reader
                .by_ref()
                .take(OUTPUT_MAX_BYTES as u64 + 1)
                .read_until(b'\n', &mut line)?;
            match read {
                0 => return Ok(()),
                _ if line.len() <= OUTPUT_MAX_BYTES => {
                    manager.append(&run_id, event_type, Some(&line));
                }
                _ => {
                    manager.append(&run_id, event_type, None);
                    if !line.ends_with(b"\n") {
                        reader.skip_until(b'\n')?;
                    }
                }
            }
        }
    })
}

pub(super) fn append_output(record: &mut RunRecord, event_type: &str, bytes: &[u8]) {
    let text = crate::redaction_redact_secret_like_text(&String::from_utf8_lossy(bytes));
    if text.is_empty() {
        return;
    }
    let mut pending = text.as_str();
    while !pending.is_empty() {
        let (event_text, remainder) =
            pending.split_at(pending.floor_char_boundary(MAX_RUN_EVENT_TEXT_BYTES));
        let remaining = OUTPUT_MAX_BYTES.saturating_sub(record.output.len());
        let append_end = event_text.floor_char_boundary(remaining);
        record.output.push_str(&event_text[..append_end]);
        record.output_truncated |= append_end < event_text.len();
        append_event(record, event_type, event_text);
        pending = remainder;
    }
    if record.output_truncated {
        mark_output_truncated(record);
    }
}

pub(super) fn mark_output_truncated(record: &mut RunRecord) {
    record.output_truncated = true;
    if !record
        .events
        .iter()
        .any(|event| event.event_type == "output_truncated")
    {
        append_event(record, "output_truncated", "output limit reached");
    }
}

pub(super) fn events_page(record: &RunRecord, after_seq: u64, limit: usize) -> RunEvents {
    let first_seq = record
        .events
        .front()
        .map_or(record.next_seq, |event| event.seq);
    RunEvents {
        events: record
            .events
            .iter()
            .filter(|event| event.seq > after_seq)
            .take(limit.min(MAX_RUN_EVENTS))
            .cloned()
            .collect(),
        next_seq: record.next_seq,
        truncated: after_seq.saturating_add(1) < first_seq,
    }
}

pub(super) fn push_event(record: &mut RunRecord, event_type: &str, text: &str) {
    append_event(
        record,
        event_type,
        &text[..text.floor_char_boundary(MAX_RUN_EVENT_TEXT_BYTES)],
    );
}

fn append_event(record: &mut RunRecord, event_type: &str, text: &str) {
    record.events.push_back(RunEvent {
        seq: record.next_seq,
        event_type: event_type.to_owned(),
        text: text.to_owned(),
    });
    record.next_seq = record.next_seq.saturating_add(1);
    let excess = record.events.len().saturating_sub(MAX_RUN_EVENTS);
    record.events.drain(..excess);
}

pub(super) fn summary_json(run_id: &str, record: &RunRecord) -> Value {
    json!({
        "run_id": run_id,
        "state": record.state.as_str(),
        "created_at": record.created_at,
        "started_at": record.started_at,
        "finished_at": record.finished_at,
        "exit_status": record.exit_status,
        "provider": record.provider,
        "model": record.model,
        "reasoning_effort": record.reasoning_effort,
        "cancellation_requested": record.cancel.load(Ordering::SeqCst),
    })
}

pub(super) fn new_run_id() -> Result<String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).context("failed to generate expose run id")?;
    Ok(format!(
        "spr_{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    ))
}
