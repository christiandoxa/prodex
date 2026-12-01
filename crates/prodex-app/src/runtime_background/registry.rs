use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use crate::{
    RUNTIME_BROKER_METADATA_BY_LOG_PATH, RuntimeBrokerMetadata, RuntimeRotationProxyShared,
    StateFileLock, clear_runtime_proxy_continuity_failure_reason_metrics,
    unregister_runtime_presidio_redaction_proxy_state,
};

pub(crate) struct RuntimeProxyMarkerGuard {
    log_path: PathBuf,
}

impl RuntimeProxyMarkerGuard {
    pub(crate) fn new(log_path: &Path) -> Self {
        Self {
            log_path: log_path.to_path_buf(),
        }
    }
}

impl Drop for RuntimeProxyMarkerGuard {
    fn drop(&mut self) {
        clear_runtime_proxy_continuity_failure_reason_metrics(&self.log_path);
        unregister_runtime_proxy_persistence_mode(&self.log_path);
        unregister_runtime_broker_metadata(&self.log_path);
        unregister_runtime_presidio_redaction_proxy_state(&self.log_path);
    }
}

#[derive(Debug, Default)]
pub(crate) struct RuntimeScheduledSaveScope {
    state: Mutex<RuntimeScheduledSaveScopeState>,
    idle: Condvar,
}

#[derive(Debug, Default)]
struct RuntimeScheduledSaveScopeState {
    enabled: bool,
    outstanding: usize,
    owner_lock: Option<StateFileLock>,
    profile_registrations: Option<Arc<BTreeMap<String, String>>>,
}

impl RuntimeScheduledSaveScope {
    fn state(&self) -> MutexGuard<'_, RuntimeScheduledSaveScopeState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn observe_profile_registrations(&self, registrations: BTreeMap<String, String>) {
        self.state().profile_registrations = Some(Arc::new(registrations));
    }

    pub(crate) fn profile_registrations(&self) -> Option<Arc<BTreeMap<String, String>>> {
        self.state().profile_registrations.clone()
    }

    pub(crate) fn close(&self) -> bool {
        let mut state = self.state();
        state.enabled = false;
        state.outstanding != 0
    }

    pub(crate) fn wait_until_idle(&self, deadline: Instant) -> bool {
        let mut state = self.state();
        while state.outstanding != 0 {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            let (next, _) = self
                .idle
                .wait_timeout(state, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state = next;
        }
        true
    }

    pub(crate) fn retain_owner_until_idle(&self, owner_lock: Option<StateFileLock>) {
        let mut state = self.state();
        if state.outstanding != 0 {
            state.owner_lock = owner_lock;
        }
    }
}

/// Counts queued and in-flight saves until the worker or queue drops the job.
#[derive(Debug)]
pub(crate) struct RuntimeScheduledSaveTicket(Arc<RuntimeScheduledSaveScope>);

impl RuntimeScheduledSaveTicket {
    pub(crate) fn profile_registrations(&self) -> Option<Arc<BTreeMap<String, String>>> {
        self.0.profile_registrations()
    }

    pub(crate) fn ready_at(&self, ready_at: Instant) -> Instant {
        if self.0.state().enabled {
            ready_at
        } else {
            ready_at.min(Instant::now())
        }
    }
}

impl Drop for RuntimeScheduledSaveTicket {
    fn drop(&mut self) {
        let owner_lock = {
            let mut state = self.0.state();
            state.outstanding -= 1;
            if state.outstanding == 0 {
                self.0.idle.notify_all();
                state.owner_lock.take()
            } else {
                None
            }
        };
        drop(owner_lock);
    }
}

fn runtime_persistence_mode_by_log_path()
-> &'static Mutex<BTreeMap<PathBuf, Arc<RuntimeScheduledSaveScope>>> {
    static MODES: OnceLock<Mutex<BTreeMap<PathBuf, Arc<RuntimeScheduledSaveScope>>>> =
        OnceLock::new();
    MODES.get_or_init(|| Mutex::new(BTreeMap::new()))
}

pub(crate) fn register_runtime_proxy_persistence_mode(
    log_path: &Path,
    enabled: bool,
) -> Arc<RuntimeScheduledSaveScope> {
    let mut modes = runtime_persistence_mode_by_log_path()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let scope = Arc::clone(modes.entry(log_path.to_path_buf()).or_default());
    scope.state().enabled = enabled;
    scope
}

pub(crate) fn unregister_runtime_proxy_persistence_mode(log_path: &Path) {
    let mut modes = runtime_persistence_mode_by_log_path()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    modes.remove(log_path);
}

pub(crate) fn runtime_proxy_persistence_enabled_for_log_path(log_path: &Path) -> bool {
    runtime_scheduled_save_scope(log_path)
        .map(|scope| scope.state().enabled)
        .unwrap_or(cfg!(test))
}

pub(crate) fn runtime_scheduled_save_scope(
    log_path: &Path,
) -> Option<Arc<RuntimeScheduledSaveScope>> {
    runtime_persistence_mode_by_log_path()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(log_path)
        .cloned()
}

pub(crate) fn begin_runtime_scheduled_save(log_path: &Path) -> Option<RuntimeScheduledSaveTicket> {
    let scope = runtime_scheduled_save_scope(log_path)?;
    let mut state = scope.state();
    if !state.enabled {
        return None;
    }
    state.outstanding += 1;
    drop(state);
    Some(RuntimeScheduledSaveTicket(scope))
}

pub(crate) fn runtime_proxy_persistence_enabled(shared: &RuntimeRotationProxyShared) -> bool {
    runtime_proxy_persistence_enabled_for_log_path(&shared.log_path)
}

pub(crate) fn runtime_broker_metadata_by_log_path()
-> &'static Mutex<BTreeMap<PathBuf, RuntimeBrokerMetadata>> {
    RUNTIME_BROKER_METADATA_BY_LOG_PATH.get_or_init(|| Mutex::new(BTreeMap::new()))
}

pub(crate) fn register_runtime_broker_metadata(log_path: &Path, metadata: RuntimeBrokerMetadata) {
    let mut metadata_by_path = runtime_broker_metadata_by_log_path()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    metadata_by_path.insert(log_path.to_path_buf(), metadata);
}

pub(crate) fn unregister_runtime_broker_metadata(log_path: &Path) {
    let mut metadata_by_path = runtime_broker_metadata_by_log_path()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    metadata_by_path.remove(log_path);
}

pub(crate) fn runtime_broker_metadata_for_log_path(
    log_path: &Path,
) -> Option<RuntimeBrokerMetadata> {
    runtime_broker_metadata_by_log_path()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(log_path)
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn runtime_proxy_marker_guard_removes_registered_persistence_mode() {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let log_path = PathBuf::from(format!("/tmp/prodex-marker-{suffix}.log"));
        let guard = RuntimeProxyMarkerGuard::new(&log_path);
        register_runtime_proxy_persistence_mode(&log_path, false);

        assert!(!runtime_proxy_persistence_enabled_for_log_path(&log_path));

        drop(guard);

        assert!(runtime_proxy_persistence_enabled_for_log_path(&log_path));
    }
}
