use crate::MojoError;

mod detail_plan;
mod details;
mod labels;
pub use detail_plan::operational_event_detail_plan;
pub use details::{OperationalDetailText, render_operational_details};
pub use labels::render_log_event_label;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationalDetailFormat {
    Plain,
    Percent,
    Endpoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OperationalDetailSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub format: OperationalDetailFormat,
}

const MAX_LOG_DISPLAY_BYTES: usize = 67_108_864;
const OPERATIONAL_SOURCE_LABELS: &[&str] = &[
    "request", "mcp", "agent", "route", "quota", "retry", "backoff", "health", "error", "model",
    "upstream", "stream", "response", "terminal", "tool", "load", "smart", "compact", "event",
];

fn fixed_label(value: i64, values: &[&'static str]) -> Result<&'static str, MojoError> {
    usize::try_from(value)
        .ok()
        .and_then(|index| values.get(index).copied())
        .ok_or(MojoError::InvalidInput)
}

pub fn runtime_websocket_local_pressure_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &[
            "dns_resolve_timeout",
            "dns_resolve_executor_overflow",
            "tcp_connect_executor_overflow",
        ],
    )
}

pub fn runtime_websocket_task_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(value, &["tcp_connect", "dns_resolve"])
}

pub fn runtime_websocket_worker_thread_prefix(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(value, &["prodex-ws-connect", "prodex-ws-dns"])
}

pub fn runtime_websocket_dispatcher_thread_name(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &["prodex-ws-connect-dispatch", "prodex-ws-dns-dispatch"],
    )
}

pub fn runtime_websocket_overflow_enqueue_event(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &[
            "websocket_connect_overflow_enqueue",
            "websocket_dns_overflow_enqueue",
        ],
    )
}

pub fn runtime_websocket_overflow_dispatch_event(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &[
            "websocket_connect_overflow_dispatch",
            "websocket_dns_overflow_dispatch",
        ],
    )
}

pub fn runtime_websocket_overflow_reject_event(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &[
            "websocket_connect_overflow_reject",
            "websocket_dns_overflow_reject",
        ],
    )
}

pub fn runtime_websocket_direct_fallback_reason_label(
    value: i64,
) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &["precommit_budget_exhausted", "candidate_exhausted"],
    )
}

pub fn runtime_http_error_class_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &[
            "quota",
            "rate_limited",
            "profile_unavailable",
            "overload",
            "transient_5xx",
            "other",
        ],
    )
}

pub fn runtime_http_error_action_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(value, &["pass_through", "rotate_profile", "retry_profile"])
}

pub fn runtime_precommit_quota_block_reason_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &[
            "quota_exhausted_before_send",
            "quota_critical_floor_before_send",
            "quota_windows_unavailable_after_reprobe",
        ],
    )
}

pub fn runtime_quota_pressure_band_reason_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &[
            "quota_healthy",
            "quota_thin",
            "quota_critical",
            "quota_exhausted",
            "quota_unknown",
        ],
    )
}

pub fn runtime_quota_window_status_reason_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &["ready", "thin", "critical", "exhausted", "unknown"],
    )
}

pub fn runtime_quota_source_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(value, &["probe_cache", "persisted_snapshot"])
}

pub fn runtime_previous_response_fallback_shape_label(
    value: i64,
) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &[
            "none",
            "tool_output_only",
            "empty_input",
            "session_replayable",
            "continuation_only",
        ],
    )
}

pub fn runtime_previous_response_retry_reason_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &["non_blocking_retry", "locked_affinity_no_turn_state"],
    )
}

pub fn runtime_previous_response_chain_reason_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &[
            "previous_response_not_found",
            "previous_response_not_found_locked_affinity",
        ],
    )
}

pub fn runtime_previous_response_outcome_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &[
            "blocked_without_affinity",
            "blocked_nonreplayable_without_affinity",
        ],
    )
}

pub fn runtime_soft_affinity_policy_reason_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &[
            "",
            "quota_windows_unavailable",
            "quota_exhausted_before_send",
            "quota_exhausted",
            "quota_healthy",
            "quota_thin",
            "quota_critical",
            "quota_unknown",
        ],
    )
}

pub fn runtime_affinity_unavailable_reason_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &[
            "",
            "hard_binding_conflict",
            "binding_identity_mismatch",
            "hard_binding_unavailable",
            "bound_profile_unavailable",
            "selection_backoff",
            "route_circuit_half_open_probe_wait",
        ],
    )
}

pub fn runtime_affinity_selection_kind_label(value: i64) -> Result<&'static str, MojoError> {
    fixed_label(
        value,
        &["compact_followup", "pinned", "turn_state", "session"],
    )
}

#[cfg(test)]
#[path = "observability/tests.rs"]
mod tests;
