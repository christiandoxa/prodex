use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
#[cfg(test)]
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::{
    AppPaths, RUNTIME_CONTINUATION_JOURNAL_QUEUE_PRESSURE_THRESHOLD,
    RUNTIME_CONTINUATION_JOURNAL_SAVE_QUEUE, RUNTIME_PROBE_REFRESH_QUEUE_PRESSURE_THRESHOLD,
    RUNTIME_STATE_SAVE_QUEUE, RUNTIME_STATE_SAVE_QUEUE_PRESSURE_THRESHOLD, StateFileLock,
    runtime_continuation_journal_file_path, runtime_scheduled_save_scope,
};

use super::super::worker_spawn::spawn_runtime_background_worker_or_log;
use super::{
    RuntimeContinuationJournalSaveQueue, RuntimeStateSaveQueue,
    runtime_continuation_journal_save_worker_loop, runtime_state_save_worker_loop,
};

pub(crate) fn runtime_state_save_queue() -> Arc<RuntimeStateSaveQueue> {
    Arc::clone(RUNTIME_STATE_SAVE_QUEUE.get_or_init(|| {
        let queue = Arc::new(RuntimeStateSaveQueue {
            pending: Mutex::new(BTreeMap::new()),
            wake: Condvar::new(),
            active: Arc::new(AtomicUsize::new(0)),
        });
        let worker_queue = Arc::clone(&queue);
        spawn_runtime_background_worker_or_log("prodex-runtime-state-save", None, move || {
            runtime_state_save_worker_loop(worker_queue)
        });
        queue
    }))
}

pub(crate) fn runtime_continuation_journal_save_queue() -> Arc<RuntimeContinuationJournalSaveQueue>
{
    Arc::clone(RUNTIME_CONTINUATION_JOURNAL_SAVE_QUEUE.get_or_init(|| {
        let queue = Arc::new(RuntimeContinuationJournalSaveQueue {
            pending: Mutex::new(BTreeMap::new()),
            wake: Condvar::new(),
            active: Arc::new(AtomicUsize::new(0)),
        });
        let worker_queue = Arc::clone(&queue);
        spawn_runtime_background_worker_or_log(
            "prodex-runtime-continuation-journal-save",
            None,
            move || runtime_continuation_journal_save_worker_loop(worker_queue),
        );
        queue
    }))
}

pub(crate) fn runtime_state_save_queue_backlog() -> usize {
    runtime_state_save_queue()
        .pending
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .len()
}

#[cfg(test)]
pub(crate) fn runtime_state_save_queue_active() -> usize {
    runtime_state_save_queue().active.load(Ordering::SeqCst)
}

pub(crate) fn runtime_continuation_journal_queue_backlog() -> usize {
    runtime_continuation_journal_save_queue()
        .pending
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .len()
}

pub(crate) fn drain_runtime_scheduled_saves(
    log_path: &Path,
    owner_lock: &mut Option<StateFileLock>,
    timeout: Duration,
) -> bool {
    let Some(scope) = runtime_scheduled_save_scope(log_path) else {
        return true;
    };
    if !scope.close() {
        return true;
    }

    let now = Instant::now();
    if let Some(queue) = RUNTIME_STATE_SAVE_QUEUE.get() {
        advance_pending_runtime_saves(&queue.pending, &queue.wake, |job| {
            if job.log_path.as_path() == log_path {
                job.ready_at = job.ready_at.min(now);
            }
        });
    }
    if let Some(queue) = RUNTIME_CONTINUATION_JOURNAL_SAVE_QUEUE.get() {
        advance_pending_runtime_saves(&queue.pending, &queue.wake, |job| {
            if job.log_path.as_path() == log_path {
                job.ready_at = job.ready_at.min(now);
            }
        });
    }

    if scope.wait_until_idle(now + timeout) {
        return true;
    }
    // A detached save can outlive the wait. It must finish before a new owner takes over.
    scope.retain_owner_until_idle(owner_lock.take());
    false
}

fn advance_pending_runtime_saves<J>(
    pending: &Mutex<BTreeMap<PathBuf, J>>,
    wake: &Condvar,
    advance: impl FnMut(&mut J),
) {
    pending
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .values_mut()
        .for_each(advance);
    wake.notify_one();
}

pub(crate) fn invalidate_pending_runtime_saves(paths: &AppPaths) {
    if let Some(queue) = RUNTIME_STATE_SAVE_QUEUE.get() {
        let removed = queue
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&paths.state_file)
            .is_some();
        if removed {
            queue.wake.notify_one();
        }
    }

    if let Some(queue) = RUNTIME_CONTINUATION_JOURNAL_SAVE_QUEUE.get() {
        let removed = queue
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&runtime_continuation_journal_file_path(paths))
            .is_some();
        if removed {
            queue.wake.notify_one();
        }
    }
}

#[cfg(test)]
pub(crate) fn runtime_continuation_journal_queue_active() -> usize {
    runtime_continuation_journal_save_queue()
        .active
        .load(Ordering::SeqCst)
}

pub(crate) fn runtime_proxy_queue_pressure_active(
    state_save_backlog: usize,
    continuation_journal_backlog: usize,
    probe_refresh_backlog: usize,
) -> bool {
    prodex_runtime_state::runtime_proxy_queue_pressure_active(
        state_save_backlog,
        continuation_journal_backlog,
        probe_refresh_backlog,
        runtime_background_queue_pressure_thresholds(),
    )
}

pub(crate) fn runtime_background_queue_enqueue_plan(
    kind: prodex_runtime_state::RuntimeBackgroundQueueKind,
    pending_len_after_enqueue: usize,
) -> prodex_runtime_state::RuntimeBackgroundQueueEnqueuePlan {
    prodex_runtime_state::runtime_background_queue_enqueue_plan(
        kind,
        pending_len_after_enqueue,
        runtime_background_queue_pressure_thresholds(),
    )
}

fn runtime_background_queue_pressure_thresholds()
-> prodex_runtime_state::RuntimeBackgroundQueuePressureThresholds {
    prodex_runtime_state::RuntimeBackgroundQueuePressureThresholds {
        state_save: RUNTIME_STATE_SAVE_QUEUE_PRESSURE_THRESHOLD,
        continuation_journal: RUNTIME_CONTINUATION_JOURNAL_QUEUE_PRESSURE_THRESHOLD,
        probe_refresh: RUNTIME_PROBE_REFRESH_QUEUE_PRESSURE_THRESHOLD,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AppState, AppStateIoExt, ProfileEntry, ProfileProvider, ResponseProfileBinding,
        RuntimeContinuationJournalSaveJob, RuntimeContinuationJournalSavePayload,
        RuntimeContinuationJournalSnapshot, RuntimeContinuationStore, RuntimeProxyMarkerGuard,
        RuntimeScheduledSavePayload, RuntimeStateSaveJob, RuntimeStateSavePayload,
        RuntimeStateSaveSnapshot, TestEnvVarGuard, begin_runtime_scheduled_save,
        load_runtime_continuation_journal_with_recovery, register_runtime_proxy_persistence_mode,
        try_acquire_runtime_owner_lock,
    };
    use chrono::Local;
    use std::sync::atomic::AtomicU64;

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let name = crate::runtime_random_token("prodex-save-test").unwrap();
            let path = crate::test_temp_root().join(name);
            secret_store::ensure_private_directory(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn shutdown_drains_only_this_proxys_pending_state_and_journal() {
        let _env = TestEnvVarGuard::lock();
        let temporary = TestDir::new();
        let paths = app_paths(&temporary.0);
        let mut owner = try_acquire_runtime_owner_lock(&paths).unwrap();
        assert!(owner.is_some());
        let log_path = paths.root.join("runtime.log");
        let _marker = register_owner(&log_path);
        let unrelated_log = paths.root.join("unrelated.log");
        let _unrelated_marker = register_owner(&unrelated_log);
        let _unrelated_ticket = begin_runtime_scheduled_save(&unrelated_log).unwrap();

        let queued_at = Instant::now();
        let ready_at = queued_at + Duration::from_secs(60);
        let bound_at = Local::now().timestamp();
        let state = AppState {
            active_profile: Some("main".to_owned()),
            profiles: BTreeMap::from([(
                "main".to_owned(),
                ProfileEntry {
                    codex_home: paths.managed_profiles_root.join("main"),
                    managed: true,
                    email: None,
                    provider: ProfileProvider::Openai,
                },
            )]),
            ..AppState::default()
        };
        let continuations = RuntimeContinuationStore {
            response_profile_bindings: BTreeMap::from([(
                "resp_shutdown".to_owned(),
                ResponseProfileBinding {
                    profile_name: "main".to_owned(),
                    bound_at,
                    binding_identity: None,
                },
            )]),
            ..RuntimeContinuationStore::default()
        };

        runtime_state_save_queue().pending.lock().unwrap().insert(
            paths.state_file.clone(),
            RuntimeStateSaveJob {
                payload: RuntimeScheduledSavePayload {
                    payload: RuntimeStateSavePayload::Snapshot(RuntimeStateSaveSnapshot {
                        paths: paths.clone(),
                        state: state.clone(),
                        continuations: RuntimeContinuationStore::default(),
                        profile_scores: BTreeMap::new(),
                        usage_snapshots: BTreeMap::new(),
                        backoffs: Default::default(),
                    }),
                    ticket: begin_runtime_scheduled_save(&log_path).unwrap(),
                },
                revision: 1,
                latest_revision: Arc::new(AtomicU64::new(1)),
                log_path: log_path.clone(),
                reason: "test".to_owned(),
                queued_at,
                ready_at,
            },
        );
        runtime_continuation_journal_save_queue()
            .pending
            .lock()
            .unwrap()
            .insert(
                runtime_continuation_journal_file_path(&paths),
                RuntimeContinuationJournalSaveJob {
                    payload: RuntimeScheduledSavePayload {
                        payload: RuntimeContinuationJournalSavePayload::Snapshot(
                            RuntimeContinuationJournalSnapshot {
                                paths: paths.clone(),
                                profiles: state.profiles.clone(),
                                continuations,
                            },
                        ),
                        ticket: begin_runtime_scheduled_save(&log_path).unwrap(),
                    },
                    log_path: log_path.clone(),
                    reason: "test".to_owned(),
                    saved_at: bound_at,
                    queued_at,
                    ready_at,
                },
            );

        assert!(!paths.state_file.exists());
        assert!(!runtime_continuation_journal_file_path(&paths).exists());
        let drained = drain_runtime_scheduled_saves(&log_path, &mut owner, Duration::from_secs(5));
        invalidate_pending_runtime_saves(&paths);
        assert!(drained);
        assert_eq!(AppState::load(&paths).unwrap(), state);
        let journal =
            load_runtime_continuation_journal_with_recovery(&paths, &state.profiles).unwrap();
        assert_eq!(
            journal.value.continuations.response_profile_bindings["resp_shutdown"].profile_name,
            "main"
        );
        assert!(owner.is_some());
    }

    #[test]
    fn shutdown_timeout_keeps_ownership_until_accepted_work_finishes() {
        let temporary = TestDir::new();
        let paths = app_paths(&temporary.0);
        let log_path = paths.root.join("runtime.log");
        let _marker = register_owner(&log_path);
        let mut owner = try_acquire_runtime_owner_lock(&paths).unwrap();
        assert!(owner.is_some());
        let accepted = begin_runtime_scheduled_save(&log_path).unwrap();

        assert!(!drain_runtime_scheduled_saves(
            &log_path,
            &mut owner,
            Duration::ZERO
        ));
        assert!(begin_runtime_scheduled_save(&log_path).is_none());
        assert!(owner.is_none());
        assert!(try_acquire_runtime_owner_lock(&paths).unwrap().is_none());
        assert!(accepted.ready_at(Instant::now() + Duration::from_secs(60)) <= Instant::now());

        drop(accepted);
        assert!(try_acquire_runtime_owner_lock(&paths).unwrap().is_some());
    }

    fn register_owner(log_path: &Path) -> RuntimeProxyMarkerGuard {
        register_runtime_proxy_persistence_mode(log_path, true);
        RuntimeProxyMarkerGuard::new(log_path)
    }

    fn app_paths(root: &Path) -> AppPaths {
        AppPaths {
            root: root.to_path_buf(),
            state_file: root.join("state.json"),
            managed_profiles_root: root.join("profiles"),
            shared_codex_root: root.join("shared-codex"),
            legacy_shared_codex_root: root.join("shared"),
        }
    }
}
