use super::*;

pub(crate) fn schedule_runtime_continuation_journal_save_from_runtime(
    shared: &RuntimeRotationProxyShared,
    runtime: &RuntimeRotationState,
    mutation: &RuntimeStateMutation,
) {
    if !runtime_proxy_persistence_enabled(shared) {
        return;
    }
    if cfg!(test) {
        schedule_runtime_continuation_journal_save(
            shared,
            runtime_continuation_store_snapshot(runtime),
            runtime.state.profiles.clone(),
            runtime.paths.clone(),
            mutation,
        );
        return;
    }
    schedule_runtime_continuation_journal_save_payload(
        shared,
        runtime_continuation_journal_file_path(&runtime.paths),
        RuntimeContinuationJournalSavePayload::Live(shared.clone()),
        mutation,
        &mutation.reason(),
    );
}

pub(crate) fn schedule_runtime_continuation_journal_save(
    shared: &RuntimeRotationProxyShared,
    continuations: RuntimeContinuationStore,
    profiles: BTreeMap<String, ProfileEntry>,
    paths: AppPaths,
    mutation: &RuntimeStateMutation,
) {
    let reason = mutation.reason();
    if !runtime_proxy_persistence_enabled(shared) {
        runtime_proxy_log(
            shared,
            runtime_proxy_structured_log_message(
                "continuation_journal_save_suppressed",
                [
                    runtime_proxy_log_field("role", "follower"),
                    runtime_proxy_log_field("reason", &reason),
                    runtime_proxy_log_field(
                        "path",
                        runtime_continuation_journal_file_path(&paths)
                            .display()
                            .to_string(),
                    ),
                ],
            ),
        );
        return;
    }
    if cfg!(test) {
        runtime_proxy_log(
            shared,
            runtime_proxy_structured_log_message(
                "continuation_journal_save_inline",
                [
                    runtime_proxy_log_field("reason", &reason),
                    runtime_proxy_log_field("backlog", "0"),
                ],
            ),
        );
        let saved_at = Local::now().timestamp();
        let profile_registrations = runtime_scheduled_save_scope(&shared.log_path)
            .and_then(|scope| scope.profile_registrations());
        match save_runtime_continuation_journal_with_registrations(
            &paths,
            &continuations,
            &profiles,
            profile_registrations.as_deref(),
            saved_at,
        ) {
            Ok(()) => runtime_proxy_log(
                shared,
                runtime_proxy_structured_log_message(
                    "continuation_journal_save_ok",
                    [
                        runtime_proxy_log_field("saved_at", saved_at.to_string()),
                        runtime_proxy_log_field("reason", &reason),
                        runtime_proxy_log_field("lag_ms", "0"),
                    ],
                ),
            ),
            Err(err) => runtime_proxy_log(
                shared,
                runtime_proxy_structured_log_message(
                    "continuation_journal_save_error",
                    [
                        runtime_proxy_log_field("saved_at", saved_at.to_string()),
                        runtime_proxy_log_field("reason", &reason),
                        runtime_proxy_log_field("lag_ms", "0"),
                        runtime_proxy_log_field("stage", "write"),
                        runtime_proxy_log_field("os_error", runtime_scheduled_save_os_error(&err)),
                        runtime_proxy_log_field("error", runtime_scheduled_save_error(&err)),
                    ],
                ),
            ),
        }
        return;
    }
    schedule_runtime_continuation_journal_save_payload(
        shared,
        runtime_continuation_journal_file_path(&paths),
        RuntimeContinuationJournalSavePayload::Snapshot(RuntimeContinuationJournalSnapshot {
            paths,
            continuations,
            profiles,
        }),
        mutation,
        &reason,
    );
}

fn schedule_runtime_continuation_journal_save_payload(
    shared: &RuntimeRotationProxyShared,
    journal_path: PathBuf,
    payload: RuntimeContinuationJournalSavePayload,
    mutation: &RuntimeStateMutation,
    reason: &str,
) {
    let Some(ticket) = begin_runtime_scheduled_save(&shared.log_path) else {
        return;
    };
    let enqueue_plan = runtime_continuation_journal_save_enqueue_plan(mutation, Instant::now());
    let queue_plan = enqueue_runtime_continuation_journal_save_job(
        &runtime_continuation_journal_save_queue(),
        journal_path,
        RuntimeContinuationJournalSaveJob {
            payload: RuntimeScheduledSavePayload { payload, ticket },
            log_path: shared.log_path.clone(),
            reason: reason.to_owned(),
            saved_at: Local::now().timestamp(),
            queued_at: enqueue_plan.queued_at,
            ready_at: enqueue_plan.ready_at,
        },
    );
    let backlog = queue_plan.backlog;
    runtime_proxy_log(
        shared,
        runtime_proxy_structured_log_message(
            "continuation_journal_save_queued",
            [
                runtime_proxy_log_field("reason", reason),
                runtime_proxy_log_field("backlog", backlog.to_string()),
                runtime_proxy_log_field("ready_in_ms", enqueue_plan.ready_in_ms().to_string()),
            ],
        ),
    );
    if queue_plan.pressure_active {
        runtime_proxy_log(
            shared,
            runtime_proxy_structured_log_message(
                "continuation_journal_queue_backpressure",
                [
                    runtime_proxy_log_field("reason", reason),
                    runtime_proxy_log_field("backlog", backlog.to_string()),
                ],
            ),
        );
    }
}

fn enqueue_runtime_continuation_journal_save_job(
    queue: &RuntimeContinuationJournalSaveQueue,
    journal_path: PathBuf,
    mut job: RuntimeContinuationJournalSaveJob,
) -> prodex_runtime_state::RuntimeBackgroundQueueEnqueuePlan {
    let mut pending = queue
        .pending
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(previous) = pending.get(&journal_path) {
        // A continuous stream of updates must not postpone the pending write.
        job.queued_at = job.queued_at.min(previous.queued_at);
        job.ready_at = job.ready_at.min(previous.ready_at);
    }
    job.ready_at = job.payload.ticket.ready_at(job.ready_at);
    pending.insert(journal_path, job);
    let plan = runtime_background_queue_enqueue_plan(
        prodex_runtime_state::RuntimeBackgroundQueueKind::ContinuationJournal,
        pending.len(),
    );
    drop(pending);
    queue.wake.notify_one();
    plan
}

pub(crate) fn runtime_continuation_journal_snapshot_from_runtime(
    runtime: &RuntimeRotationState,
) -> RuntimeContinuationJournalSnapshot {
    RuntimeContinuationJournalSnapshot {
        paths: runtime.paths.clone(),
        continuations: runtime_continuation_store_snapshot(runtime),
        profiles: runtime.state.profiles.clone(),
    }
}

pub(crate) fn runtime_continuation_journal_snapshot_from_shared(
    shared: &RuntimeRotationProxyShared,
) -> Result<RuntimeContinuationJournalSnapshot> {
    let mut runtime = shared
        .runtime
        .lock()
        .map_err(|_| anyhow::anyhow!("runtime auto-rotate state is poisoned"))?;
    compact_runtime_continuation_state_in_place(&mut runtime);
    Ok(runtime_continuation_journal_snapshot_from_runtime(&runtime))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuation_journal_coalescing_keeps_earliest_deadline() {
        let queue = RuntimeContinuationJournalSaveQueue {
            pending: Mutex::new(BTreeMap::new()),
            wake: Condvar::new(),
            active: Arc::new(AtomicUsize::new(0)),
        };
        let root = PathBuf::from("prodex");
        let paths = AppPaths {
            state_file: root.join("state.json"),
            managed_profiles_root: root.join("profiles"),
            shared_codex_root: root.join("shared-codex"),
            legacy_shared_codex_root: root.join("shared"),
            root,
        };
        let journal_path = runtime_continuation_journal_file_path(&paths);
        let log_path = paths.root.join("runtime.log");
        let _marker = RuntimeProxyMarkerGuard::new(&log_path);
        register_runtime_proxy_persistence_mode(&log_path, true);
        let start = Instant::now();
        let enqueue = |offset_ms, debounce_ms, saved_at| {
            let queued_at = start + Duration::from_millis(offset_ms);
            let mut continuations = RuntimeContinuationStore::default();
            continuations
                .statuses
                .session_release_epochs
                .insert("test-session".into(), saved_at);
            enqueue_runtime_continuation_journal_save_job(
                &queue,
                journal_path.clone(),
                RuntimeContinuationJournalSaveJob {
                    payload: RuntimeScheduledSavePayload {
                        payload: RuntimeContinuationJournalSavePayload::Snapshot(
                            RuntimeContinuationJournalSnapshot {
                                paths: paths.clone(),
                                continuations,
                                profiles: BTreeMap::new(),
                            },
                        ),
                        ticket: begin_runtime_scheduled_save(&log_path).unwrap(),
                    },
                    log_path: log_path.clone(),
                    reason: "test".to_owned(),
                    saved_at,
                    queued_at,
                    ready_at: queued_at + Duration::from_millis(debounce_ms),
                },
            );
        };

        enqueue(0, 150, 1);
        enqueue(10, 150, 2);
        assert_eq!(
            queue.pending.lock().unwrap()[&journal_path].ready_at,
            start + Duration::from_millis(150)
        );

        enqueue(20, 0, 3);
        enqueue(30, 150, 4);
        let mut pending = queue.pending.lock().unwrap();
        let RuntimeDueJobs::Due(jobs) =
            runtime_take_due_scheduled_jobs(&mut pending, start + Duration::from_millis(30))
        else {
            panic!("a later debounced update must keep the urgent write due");
        };
        let job = &jobs[&journal_path];
        assert!(pending.is_empty());
        assert_eq!(job.queued_at, start);
        assert_eq!(job.ready_at, start + Duration::from_millis(20));
        assert_eq!(job.saved_at, 4);
        let RuntimeScheduledSavePayload {
            payload: RuntimeContinuationJournalSavePayload::Snapshot(snapshot),
            ..
        } = &job.payload
        else {
            panic!("the latest snapshot must be queued");
        };
        assert_eq!(
            snapshot.continuations.statuses.session_release_epochs["test-session"],
            4
        );
    }
}
