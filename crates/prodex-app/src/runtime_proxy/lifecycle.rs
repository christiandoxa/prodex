use super::*;

#[path = "lifecycle/audit.rs"]
mod audit;
mod queue;
#[path = "lifecycle/wait.rs"]
mod wait;
pub(crate) use audit::audit_runtime_proxy_startup_state;
pub(crate) use queue::RuntimeProxyRequestQueue;
#[cfg(test)]
pub(crate) use wait::wait_for_runtime_probe_refresh_since;
pub(crate) use wait::{
    RuntimeProfileInFlightWaitOutcome, runtime_probe_refresh_wait_outcome_since,
    runtime_profile_inflight_release_revision, runtime_profile_inflight_wait_outcome_label,
    runtime_profile_inflight_wait_outcome_since_with_selection_revision,
    runtime_profile_wait_outcome_label, wait_for_runtime_probe_refresh_progress,
};

pub(crate) struct RuntimeRotationProxy {
    #[cfg(test)]
    pub(crate) test_lane_admission: RuntimeProxyLaneAdmission,
    pub(crate) runtime_config: Arc<RuntimeConfig>,
    pub(crate) server: Arc<tiny_http::Server>,
    pub(crate) draining: Arc<AtomicBool>,
    pub(crate) shutdown: Arc<AtomicBool>,
    pub(crate) worker_threads: Vec<thread::JoinHandle<()>>,
    pub(crate) accept_worker_count: usize,
    pub(crate) listen_addr: std::net::SocketAddr,
    pub(crate) realtime_ws_sidecar_addr: Option<std::net::SocketAddr>,
    pub(crate) realtime_ws_model: Option<String>,
    pub(crate) log_path: PathBuf,
    pub(crate) active_request_count: Arc<AtomicUsize>,
    pub(crate) owner_lock: Option<StateFileLock>,
    pub(crate) _live_log_source: Option<RuntimeLiveLogSourceGuard>,
    pub(crate) _marker_guard: RuntimeProxyMarkerGuard,
}

impl Drop for RuntimeRotationProxy {
    fn drop(&mut self) {
        self.draining.store(true, Ordering::SeqCst);
        self.shutdown.store(true, Ordering::SeqCst);
        for worker in &self.worker_threads {
            worker.thread().unpark();
        }
        for _ in 0..self.accept_worker_count {
            self.server.unblock();
        }
        if !runtime_proxy_join_workers_on_drop() {
            let detached_workers = self.worker_threads.len();
            runtime_proxy_log_to_path(
                &self.log_path,
                &format!(
                    "runtime proxy shutdown detach_workers={detached_workers} active_requests={}",
                    self.active_request_count.load(Ordering::SeqCst)
                ),
            );
            self.worker_threads.clear();
        } else {
            while let Some(worker) = self.worker_threads.pop() {
                let _ = worker.join();
            }
        }
        if !drain_runtime_scheduled_saves(
            &self.log_path,
            &mut self.owner_lock,
            Duration::from_millis(500),
        ) {
            runtime_proxy_log_to_path(&self.log_path, "state_save_shutdown_timeout");
        }
        let _ = runtime_proxy_flush_logs_for_path(&self.log_path);
        let _ = self.owner_lock.take();
    }
}

fn runtime_proxy_join_workers_on_drop() -> bool {
    cfg!(all(test, not(windows)))
}

#[cfg(test)]
pub(crate) fn try_acquire_runtime_proxy_active_request_slot(
    shared: &RuntimeRotationProxyShared,
    transport: &str,
    path: &str,
) -> Result<RuntimeProxyActiveRequestGuard, RuntimeProxyAdmissionRejection> {
    let facts = runtime_proxy_admission_request_facts(shared, transport, path, None);
    match probe_runtime_proxy_active_request_slot(shared, transport, path, facts) {
        Ok(guard) => Ok(guard),
        Err(rejection) => {
            record_runtime_proxy_admission_rejection(shared, transport, path, rejection);
            Err(rejection)
        }
    }
}

#[derive(Clone, Copy)]
struct RuntimeProxyAdmissionRequestFacts {
    selection_revision: u64,
    lane: RuntimeRouteKind,
    bypass_lane_limit: bool,
    bypass_owned_affinity_lane_limit: bool,
}

// Project ownership before acquiring the admission notification mutex. State
// writers notify while holding runtime state, so the reverse lock order would
// deadlock all selection, quota updates and metadata requests in this proxy.
fn runtime_proxy_admission_request_facts(
    shared: &RuntimeRotationProxyShared,
    transport: &str,
    path: &str,
    request: Option<&RuntimeProxyRequest>,
) -> RuntimeProxyAdmissionRequestFacts {
    let selection_revision = shared.lane_admission.selection_change_revision();
    let lane = runtime_proxy_request_lane(path, transport == "websocket");
    let bypass_owned_affinity_lane_limit = request.is_some_and(|request| {
        runtime_proxy_request_has_owned_lane_affinity(shared, lane, request)
    });
    let bypass_lane_limit = lane == RuntimeRouteKind::Standard
        && runtime_proxy_startup_standard_lane_priority_path(path)
        || bypass_owned_affinity_lane_limit;
    RuntimeProxyAdmissionRequestFacts {
        selection_revision,
        lane,
        bypass_lane_limit,
        bypass_owned_affinity_lane_limit,
    }
}

// Atomic-only recheck: safe under lane_admission.wait(). This fact snapshot
// authorizes only admission, never provider selection or continuation replay.
fn probe_runtime_proxy_active_request_slot(
    shared: &RuntimeRotationProxyShared,
    transport: &str,
    path: &str,
    facts: RuntimeProxyAdmissionRequestFacts,
) -> Result<RuntimeProxyActiveRequestGuard, RuntimeProxyAdmissionRejection> {
    let RuntimeProxyAdmissionRequestFacts {
        lane,
        bypass_lane_limit,
        bypass_owned_affinity_lane_limit,
        ..
    } = facts;
    match shared.lane_admission.try_acquire(
        Arc::clone(&shared.active_request_count),
        shared.active_request_limit,
        lane,
        bypass_lane_limit,
    ) {
        Ok(acquired) => {
            if acquired.bypassed_lane_limit && bypass_owned_affinity_lane_limit {
                runtime_proxy_log(
                    shared,
                    format!(
                        "runtime_proxy_lane_limit_bypassed_affinity transport={transport} path={path} lane={} active={} limit={}",
                        runtime_route_kind_label(lane),
                        shared
                            .lane_admission
                            .active_counter(lane)
                            .load(Ordering::SeqCst)
                            .saturating_sub(1),
                        shared.lane_admission.limit(lane),
                    ),
                );
            }
            Ok(acquired.permit)
        }
        Err(prodex_runtime_state::RuntimeProxyAdmissionLimit::Global { active, limit }) => {
            runtime_proxy_log(
                shared,
                format!(
                    "runtime_proxy_active_limit_reached transport={transport} path={path} active={active} limit={limit}"
                ),
            );
            Err(RuntimeProxyAdmissionRejection::GlobalLimit)
        }
        Err(prodex_runtime_state::RuntimeProxyAdmissionLimit::Lane { active, limit }) => {
            runtime_proxy_log(
                shared,
                format!(
                    "runtime_proxy_lane_limit_reached transport={transport} path={path} lane={} active={active} limit={limit}",
                    runtime_route_kind_label(lane)
                ),
            );
            Err(RuntimeProxyAdmissionRejection::LaneLimit(lane))
        }
    }
}

fn runtime_proxy_request_has_owned_lane_affinity(
    shared: &RuntimeRotationProxyShared,
    lane: RuntimeRouteKind,
    request: &RuntimeProxyRequest,
) -> bool {
    let Ok(runtime) = shared.runtime.lock() else {
        return false;
    };
    let profile_exists = |profile_name: &str| runtime.state.profiles.contains_key(profile_name);
    let binding_profile_exists =
        |binding: &ResponseProfileBinding| profile_exists(binding.profile_name.as_str());

    if matches!(
        lane,
        RuntimeRouteKind::Responses | RuntimeRouteKind::Websocket
    ) {
        let previous_response_binding = runtime_request_previous_response_id(request)
            .as_deref()
            .and_then(|response_id| runtime.state.response_profile_bindings.get(response_id))
            .is_some_and(binding_profile_exists);
        let turn_state_binding = runtime_request_turn_state(request)
            .as_deref()
            .and_then(|turn_state| runtime.turn_state_bindings.get(turn_state))
            .is_some_and(binding_profile_exists);
        return runtime_proxy_crate::runtime_proxy_owned_affinity_for_route(
            lane,
            previous_response_binding,
            turn_state_binding,
        );
    }

    if lane == RuntimeRouteKind::Compact {
        if let Some(turn_state) = runtime_request_turn_state(request) {
            let compact_lineage_key = runtime_compact_turn_state_lineage_key(&turn_state);
            if runtime
                .turn_state_bindings
                .get(turn_state.as_str())
                .or_else(|| runtime.turn_state_bindings.get(&compact_lineage_key))
                .is_some_and(binding_profile_exists)
            {
                return true;
            }
        }
        if let Some(session_id) = runtime_request_session_id(request) {
            let compact_lineage_key = runtime_compact_session_lineage_key(&session_id);
            return runtime
                .session_id_bindings
                .get(session_id.as_str())
                .or_else(|| {
                    runtime
                        .state
                        .session_profile_bindings
                        .get(session_id.as_str())
                })
                .or_else(|| runtime.session_id_bindings.get(&compact_lineage_key))
                .is_some_and(binding_profile_exists);
        }
    }

    false
}

#[cfg(test)]
fn record_runtime_proxy_admission_rejection(
    shared: &RuntimeRotationProxyShared,
    transport: &str,
    path: &str,
    rejection: RuntimeProxyAdmissionRejection,
) {
    let lane = match rejection {
        RuntimeProxyAdmissionRejection::DeadlineExceeded => return,
        RuntimeProxyAdmissionRejection::GlobalLimit => {
            runtime_proxy_request_lane(path, transport == "websocket")
        }
        RuntimeProxyAdmissionRejection::LaneLimit(lane) => lane,
    };
    match rejection {
        RuntimeProxyAdmissionRejection::DeadlineExceeded => return,
        RuntimeProxyAdmissionRejection::GlobalLimit => shared
            .lane_admission
            .global_limit_rejections_total_counter(lane)
            .fetch_add(1, Ordering::Relaxed),
        RuntimeProxyAdmissionRejection::LaneLimit(lane) => shared
            .lane_admission
            .lane_limit_rejections_total_counter(lane)
            .fetch_add(1, Ordering::Relaxed),
    };
}

pub(crate) fn acquire_runtime_proxy_active_request_slot_with_wait(
    shared: &RuntimeRotationProxyShared,
    transport: &str,
    path: &str,
) -> Result<RuntimeProxyActiveRequestGuard, RuntimeProxyAdmissionRejection> {
    acquire_runtime_proxy_active_request_slot_with_wait_for_request(shared, transport, path, None)
}

struct RuntimeProxyWaitMetricGuard<'a> {
    metrics: &'a RuntimeWaitDurationMetricCounters,
    started_at: Option<Instant>,
}

impl<'a> RuntimeProxyWaitMetricGuard<'a> {
    fn new(metrics: &'a RuntimeWaitDurationMetricCounters) -> Self {
        Self {
            metrics,
            started_at: None,
        }
    }

    fn started(&self) -> bool {
        self.started_at.is_some()
    }

    fn start(&mut self) {
        self.started_at.get_or_insert_with(Instant::now);
    }
}

impl Drop for RuntimeProxyWaitMetricGuard<'_> {
    fn drop(&mut self) {
        if let Some(started_at) = self.started_at {
            self.metrics.record_wait(started_at.elapsed());
        }
    }
}

pub(crate) fn acquire_runtime_proxy_active_request_slot_with_wait_for_request(
    shared: &RuntimeRotationProxyShared,
    transport: &str,
    path: &str,
    request: Option<&RuntimeProxyRequest>,
) -> Result<RuntimeProxyActiveRequestGuard, RuntimeProxyAdmissionRejection> {
    let scoped_shared = shared.for_precommit_request();
    let shared = &scoped_shared;
    let started_at = Instant::now();
    let pressure_mode =
        runtime_proxy_pressure_mode_active_for_request_path(shared, path, transport == "websocket");
    let tuning = &shared.runtime_config.tuning;
    let budget = Duration::from_millis(if pressure_mode {
        tuning.pressure_admission_wait_budget_ms
    } else {
        tuning.admission_wait_budget_ms
    });
    let mut wait_metric =
        RuntimeProxyWaitMetricGuard::new(shared.lane_admission.admission_wait_metric_counters());
    let wait_for = if budget.is_zero() {
        Duration::from_millis(1)
    } else {
        budget
    };
    loop {
        let wait_for = shared
            .precommit_wait_slice(wait_for)
            .map_err(|_| RuntimeProxyAdmissionRejection::DeadlineExceeded)?;
        // Refresh ownership after every wake, but never with the notification
        // mutex held. The second probe below reuses these facts to avoid the
        // lost-wakeup race without reversing state -> notification lock order.
        let facts = runtime_proxy_admission_request_facts(shared, transport, path, request);
        shared
            .check_precommit_deadline()
            .map_err(|_| RuntimeProxyAdmissionRejection::DeadlineExceeded)?;
        match probe_runtime_proxy_active_request_slot(shared, transport, path, facts) {
            Ok(guard) => {
                if wait_metric.started() {
                    runtime_proxy_log(
                        shared,
                        format!(
                            "runtime_proxy_admission_recovered transport={transport} path={path} waited_ms={}",
                            started_at.elapsed().as_millis()
                        ),
                    );
                }
                return Ok(guard);
            }
            Err(rejection) => {
                let elapsed = started_at.elapsed();
                runtime_proxy_admission_wait_is_exhausted_or_started(
                    shared,
                    RuntimeProxyAdmissionWaitContext { transport, path },
                    pressure_mode,
                    budget,
                    elapsed,
                    rejection,
                    &mut wait_metric,
                );
                let (mutex, condvar) = shared.lane_admission.wait();
                let wait_guard = mutex
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                // A state writer may have notified after projection but before
                // this lock. Refresh outside the mutex instead of sleeping on
                // stale ownership and losing that wakeup.
                if shared.lane_admission.selection_change_revision() != facts.selection_revision {
                    drop(wait_guard);
                    continue;
                }
                let wait_for = shared
                    .precommit_wait_slice(wait_for)
                    .map_err(|_| RuntimeProxyAdmissionRejection::DeadlineExceeded)?;
                if let Ok(guard) =
                    probe_runtime_proxy_active_request_slot(shared, transport, path, facts)
                {
                    return Ok(guard);
                }
                let _ = condvar
                    .wait_timeout(wait_guard, wait_for)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        }
    }
}

/// Ingress must never wait behind the work it is responsible for accepting.
/// Return ownership of an unsent item immediately, including expired work.
pub(crate) fn try_enqueue_runtime_proxy_work<T, F>(
    item: T,
    shared: &RuntimeRotationProxyShared,
    try_enqueue: F,
) -> Result<(), (RuntimeProxyQueueRejection, T)>
where
    F: FnOnce(T) -> Result<(), (RuntimeProxyQueueRejection, T)>,
{
    if shared.check_precommit_deadline().is_err() {
        return Err((RuntimeProxyQueueRejection::Full, item));
    }
    try_enqueue(item)
}

struct RuntimeProxyAdmissionWaitContext<'a> {
    transport: &'a str,
    path: &'a str,
}

fn runtime_proxy_admission_wait_is_exhausted_or_started(
    shared: &RuntimeRotationProxyShared,
    context: RuntimeProxyAdmissionWaitContext<'_>,
    pressure_mode: bool,
    budget: Duration,
    elapsed: Duration,
    rejection: RuntimeProxyAdmissionRejection,
    wait_metric: &mut RuntimeProxyWaitMetricGuard<'_>,
) {
    if !wait_metric.started() {
        runtime_proxy_log(
            shared,
            format!(
                "runtime_proxy_admission_wait_started transport={} path={} poll_ms={} waited_ms={} reason={} pressure_mode={pressure_mode} mode=backpressure",
                context.transport,
                context.path,
                budget.as_millis(),
                elapsed.as_millis(),
                runtime_proxy_admission_rejection_reason(rejection),
            ),
        );
        wait_metric.start();
    }
}

fn runtime_proxy_admission_rejection_reason(
    rejection: RuntimeProxyAdmissionRejection,
) -> &'static str {
    match rejection {
        RuntimeProxyAdmissionRejection::DeadlineExceeded => "precommit_recovery_deadline",
        RuntimeProxyAdmissionRejection::GlobalLimit => "active_request_limit",
        RuntimeProxyAdmissionRejection::LaneLimit(lane) => runtime_route_kind_label(lane),
    }
}

// Keep the ingress watchdog with queued work. A new worker must not grant
// an already-expired request another full retry budget after dequeueing it.
pub(crate) struct RuntimeProxyQueuedRequest {
    pub(crate) request: tiny_http::Request,
    pub(crate) deadline: Option<Instant>,
    pub(crate) queued_at: Instant,
}

#[allow(clippy::result_large_err)]
pub(crate) fn enqueue_runtime_proxy_request(
    sender: &RuntimeProxyRequestQueue,
    request: tiny_http::Request,
    shared: &RuntimeRotationProxyShared,
) -> Result<(), (RuntimeProxyQueueRejection, tiny_http::Request)> {
    let scoped_shared = shared.for_precommit_request();
    // Keep the ingress watchdog. Upstream connection timeout is a different
    // budget and must not shorten healthy local queueing or fanout admission.
    let queued = RuntimeProxyQueuedRequest {
        request,
        deadline: scoped_shared.precommit_deadline,
        queued_at: Instant::now(),
    };
    try_enqueue_runtime_proxy_work(queued, &scoped_shared, |queued| {
        sender.try_send(queued).map_err(|returned| *returned)
    })
    .map_err(|(reason, queued)| (reason, queued.request))
}
