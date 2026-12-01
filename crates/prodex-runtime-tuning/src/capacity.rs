use super::RuntimeTuningLaneLimits;

pub fn runtime_proxy_worker_count_default(parallelism: usize) -> usize {
    parallelism.clamp(4, 12)
}

pub fn runtime_proxy_long_lived_worker_count_default(parallelism: usize) -> usize {
    parallelism.saturating_mul(2).clamp(8, 24)
}

pub fn runtime_probe_refresh_worker_count_default(parallelism: usize) -> usize {
    parallelism.clamp(2, 4)
}

pub fn runtime_proxy_async_worker_count_default(parallelism: usize) -> usize {
    parallelism.clamp(2, 4)
}

pub fn runtime_proxy_long_lived_queue_capacity_default(worker_count: usize) -> usize {
    worker_count.saturating_mul(8).clamp(128, 1_024)
}

pub fn runtime_proxy_active_request_limit_default(
    worker_count: usize,
    long_lived_worker_count: usize,
) -> usize {
    worker_count
        .saturating_add(long_lived_worker_count.saturating_mul(3))
        .clamp(64, 512)
}

pub fn runtime_proxy_log_queue_capacity_default(parallelism: usize) -> usize {
    parallelism.saturating_mul(256).clamp(1_024, 8_192)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RuntimeProxyLaneLimitOverrides {
    pub responses: Option<usize>,
    pub compact: Option<usize>,
    pub websocket: Option<usize>,
    pub standard: Option<usize>,
}

pub fn runtime_proxy_lane_limits_from_overrides(
    global_limit: usize,
    worker_count: usize,
    long_lived_worker_count: usize,
    overrides: RuntimeProxyLaneLimitOverrides,
) -> RuntimeTuningLaneLimits {
    let signed_capacity = |value| i64::try_from(value).unwrap_or(i64::MAX);
    let global = signed_capacity(global_limit.max(1));
    let lane = |value: Option<usize>, fallback| {
        value
            .filter(|value| *value != 0)
            .map_or(fallback, signed_capacity)
            .clamp(1, global) as usize
    };
    RuntimeTuningLaneLimits {
        responses: lane(overrides.responses, (global.saturating_mul(3) / 4).max(4)),
        compact: lane(overrides.compact, (global / 4).clamp(2, 6)),
        websocket: lane(
            overrides.websocket,
            signed_capacity(long_lived_worker_count.max(2)),
        ),
        standard: lane(
            overrides.standard,
            worker_count.saturating_mul(2).clamp(8, 24) as i64,
        ),
    }
}

pub fn runtime_websocket_tcp_connect_worker_count_default(parallelism: usize) -> usize {
    parallelism.clamp(4, 16)
}

pub fn runtime_websocket_tcp_connect_queue_capacity_default(worker_count: usize) -> usize {
    runtime_websocket_tcp_connect_worker_count_default(worker_count) * 8
}

pub fn runtime_websocket_tcp_connect_overflow_capacity_default(
    worker_count: usize,
    queue_capacity: usize,
) -> usize {
    let workers = runtime_websocket_tcp_connect_worker_count_default(worker_count);
    let queue = if queue_capacity == 0 {
        workers * 8
    } else {
        queue_capacity
    };
    queue.saturating_mul(4).max(workers).clamp(32, 512)
}

pub fn runtime_websocket_dns_resolve_worker_count_default(parallelism: usize) -> usize {
    parallelism.clamp(2, 8)
}

pub fn runtime_websocket_dns_resolve_queue_capacity_default(worker_count: usize) -> usize {
    worker_count.saturating_mul(4).clamp(16, 64)
}

pub fn runtime_websocket_dns_resolve_overflow_capacity_default(
    worker_count: usize,
    queue_capacity: usize,
) -> usize {
    let queue = if queue_capacity == 0 {
        runtime_websocket_dns_resolve_queue_capacity_default(worker_count)
    } else {
        queue_capacity
    };
    queue.saturating_mul(2).max(worker_count).clamp(16, 128)
}
