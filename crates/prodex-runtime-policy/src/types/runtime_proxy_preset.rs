use super::{RuntimePolicyProxyPreset, RuntimePolicyProxyPresetSelection};
use serde::Deserialize;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimePolicyProxySettings {
    #[serde(default)]
    pub preset: RuntimePolicyProxyPresetSelection,
    pub worker_count: Option<usize>,
    pub long_lived_worker_count: Option<usize>,
    pub probe_refresh_worker_count: Option<usize>,
    pub async_worker_count: Option<usize>,
    pub long_lived_queue_capacity: Option<usize>,
    pub active_request_limit: Option<usize>,
    pub profile_inflight_soft_limit: Option<usize>,
    pub profile_inflight_hard_limit: Option<usize>,
    pub responses_active_limit: Option<usize>,
    pub compact_active_limit: Option<usize>,
    pub websocket_active_limit: Option<usize>,
    pub standard_active_limit: Option<usize>,
    pub http_connect_timeout_ms: Option<u64>,
    pub stream_idle_timeout_ms: Option<u64>,
    pub compact_request_timeout_ms: Option<u64>,
    pub sse_lookahead_timeout_ms: Option<u64>,
    pub prefetch_backpressure_retry_ms: Option<u64>,
    pub prefetch_backpressure_timeout_ms: Option<u64>,
    pub prefetch_max_buffered_bytes: Option<usize>,
    pub websocket_connect_timeout_ms: Option<u64>,
    pub websocket_happy_eyeballs_delay_ms: Option<u64>,
    pub websocket_precommit_progress_timeout_ms: Option<u64>,
    pub websocket_connect_worker_count: Option<usize>,
    pub websocket_connect_queue_capacity: Option<usize>,
    pub websocket_connect_overflow_capacity: Option<usize>,
    pub websocket_dns_worker_count: Option<usize>,
    pub websocket_dns_queue_capacity: Option<usize>,
    pub websocket_dns_overflow_capacity: Option<usize>,
    pub broker_ready_timeout_ms: Option<u64>,
    pub broker_health_connect_timeout_ms: Option<u64>,
    pub broker_health_read_timeout_ms: Option<u64>,
    pub websocket_previous_response_reuse_stale_ms: Option<u64>,
    pub admission_wait_budget_ms: Option<u64>,
    pub pressure_admission_wait_budget_ms: Option<u64>,
    pub long_lived_queue_wait_budget_ms: Option<u64>,
    pub pressure_long_lived_queue_wait_budget_ms: Option<u64>,
    pub sync_probe_pressure_pause_ms: Option<u64>,
    pub responses_critical_floor_percent: Option<i64>,
    pub startup_sync_probe_warm_limit: Option<usize>,
}

impl RuntimePolicyProxySettings {
    pub fn preset(&self) -> Option<RuntimePolicyProxyPreset> {
        self.preset.get()
    }

    pub fn with_effective_preset(mut self, env_preset: Option<RuntimePolicyProxyPreset>) -> Self {
        use RuntimePolicyProxyPreset as Preset;
        let Some(preset) = env_preset.or(self.preset()) else {
            return self;
        };
        self.preset = RuntimePolicyProxyPresetSelection::selected(preset);
        let defaults = match preset {
            Preset::Default => return self,
            Preset::Low => Self {
                worker_count: Some(4),
                long_lived_worker_count: Some(8),
                probe_refresh_worker_count: Some(2),
                async_worker_count: Some(2),
                long_lived_queue_capacity: Some(128),
                active_request_limit: Some(48),
                profile_inflight_soft_limit: Some(2),
                profile_inflight_hard_limit: Some(4),
                responses_active_limit: Some(36),
                compact_active_limit: Some(3),
                websocket_active_limit: Some(8),
                standard_active_limit: Some(2),
                websocket_connect_worker_count: Some(4),
                websocket_connect_queue_capacity: Some(32),
                websocket_connect_overflow_capacity: Some(64),
                websocket_dns_worker_count: Some(2),
                websocket_dns_queue_capacity: Some(16),
                websocket_dns_overflow_capacity: Some(32),
                startup_sync_probe_warm_limit: Some(1),
                ..Self::default()
            },
            Preset::ManyTerminals => Self {
                worker_count: Some(12),
                long_lived_worker_count: Some(32),
                probe_refresh_worker_count: Some(4),
                async_worker_count: Some(4),
                long_lived_queue_capacity: Some(512),
                active_request_limit: Some(160),
                profile_inflight_soft_limit: Some(4),
                profile_inflight_hard_limit: Some(8),
                responses_active_limit: Some(120),
                compact_active_limit: Some(8),
                websocket_active_limit: Some(32),
                standard_active_limit: Some(8),
                websocket_connect_worker_count: Some(12),
                websocket_connect_queue_capacity: Some(96),
                websocket_connect_overflow_capacity: Some(384),
                websocket_dns_worker_count: Some(6),
                websocket_dns_queue_capacity: Some(48),
                websocket_dns_overflow_capacity: Some(96),
                startup_sync_probe_warm_limit: Some(2),
                ..Self::default()
            },
            Preset::Aggressive => Self {
                worker_count: Some(24),
                long_lived_worker_count: Some(96),
                probe_refresh_worker_count: Some(8),
                async_worker_count: Some(8),
                long_lived_queue_capacity: Some(1_024),
                active_request_limit: Some(384),
                profile_inflight_soft_limit: Some(8),
                profile_inflight_hard_limit: Some(16),
                responses_active_limit: Some(288),
                compact_active_limit: Some(16),
                websocket_active_limit: Some(96),
                standard_active_limit: Some(16),
                websocket_connect_worker_count: Some(16),
                websocket_connect_queue_capacity: Some(128),
                websocket_connect_overflow_capacity: Some(512),
                websocket_dns_worker_count: Some(8),
                websocket_dns_queue_capacity: Some(64),
                websocket_dns_overflow_capacity: Some(128),
                startup_sync_probe_warm_limit: Some(3),
                ..Self::default()
            },
        };
        self.worker_count = self.worker_count.or(defaults.worker_count);
        self.long_lived_worker_count = self
            .long_lived_worker_count
            .or(defaults.long_lived_worker_count);
        self.probe_refresh_worker_count = self
            .probe_refresh_worker_count
            .or(defaults.probe_refresh_worker_count);
        self.async_worker_count = self.async_worker_count.or(defaults.async_worker_count);
        self.long_lived_queue_capacity = self
            .long_lived_queue_capacity
            .or(defaults.long_lived_queue_capacity);
        self.active_request_limit = self.active_request_limit.or(defaults.active_request_limit);
        self.profile_inflight_soft_limit = self
            .profile_inflight_soft_limit
            .or(defaults.profile_inflight_soft_limit);
        self.profile_inflight_hard_limit = self
            .profile_inflight_hard_limit
            .or(defaults.profile_inflight_hard_limit);
        self.responses_active_limit = self
            .responses_active_limit
            .or(defaults.responses_active_limit);
        self.compact_active_limit = self.compact_active_limit.or(defaults.compact_active_limit);
        self.websocket_active_limit = self
            .websocket_active_limit
            .or(defaults.websocket_active_limit);
        self.standard_active_limit = self
            .standard_active_limit
            .or(defaults.standard_active_limit);
        self.websocket_connect_worker_count = self
            .websocket_connect_worker_count
            .or(defaults.websocket_connect_worker_count);
        self.websocket_connect_queue_capacity = self
            .websocket_connect_queue_capacity
            .or(defaults.websocket_connect_queue_capacity);
        self.websocket_connect_overflow_capacity = self
            .websocket_connect_overflow_capacity
            .or(defaults.websocket_connect_overflow_capacity);
        self.websocket_dns_worker_count = self
            .websocket_dns_worker_count
            .or(defaults.websocket_dns_worker_count);
        self.websocket_dns_queue_capacity = self
            .websocket_dns_queue_capacity
            .or(defaults.websocket_dns_queue_capacity);
        self.websocket_dns_overflow_capacity = self
            .websocket_dns_overflow_capacity
            .or(defaults.websocket_dns_overflow_capacity);
        self.startup_sync_probe_warm_limit = self
            .startup_sync_probe_warm_limit
            .or(defaults.startup_sync_probe_warm_limit);
        self
    }
}
