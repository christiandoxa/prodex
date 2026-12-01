use super::{MojoError, OperationalDetailFormat, OperationalDetailSpec};

use OperationalDetailFormat::{Endpoint, Percent, Plain};

static DETAILS: [OperationalDetailSpec; 62] = [
    detail("profile", "profile", Plain),
    detail("route", "route", Plain),
    detail("provider", "provider", Plain),
    detail("model", "model", Plain),
    detail("from_model", "from", Plain),
    detail("to_model", "to", Plain),
    detail("effort", "effort", Plain),
    detail("transport", "transport", Plain),
    detail("method", "method", Plain),
    detail("command", "command", Plain),
    detail("cwd", "cwd", Plain),
    detail("arg_count", "args", Plain),
    detail("env_count", "env", Plain),
    detail("stdin_bytes", "stdin_bytes", Plain),
    detail("timeout_ms", "timeout_ms", Plain),
    detail("path", "path", Endpoint),
    detail("url", "path", Endpoint),
    detail("tool_surface", "tools", Plain),
    detail("continuation", "continuation", Plain),
    detail("status", "status", Plain),
    detail("class", "class", Plain),
    detail("event_type", "event", Plain),
    detail("state", "state", Plain),
    detail("code", "code", Plain),
    detail("reason", "reason", Plain),
    detail("elapsed_ms", "latency_ms", Plain),
    detail("duration_ms", "duration_ms", Plain),
    detail("exit_code", "exit", Plain),
    detail("exit_status", "exit", Plain),
    detail("outcome", "outcome", Plain),
    detail("active", "active", Plain),
    detail("limit", "limit", Plain),
    detail("count", "count", Plain),
    detail("dropped", "dropped", Plain),
    detail("quota_band", "band", Plain),
    detail("five_hour_remaining", "5h", Percent),
    detail("weekly_remaining", "week", Percent),
    detail("until", "until", Plain),
    detail("attempt", "attempt", Plain),
    detail("retry_index", "retry", Plain),
    detail("seconds", "backoff_s", Plain),
    detail("score", "score", Plain),
    detail("delta", "delta", Plain),
    detail("chunks", "chunks", Plain),
    detail("bytes", "bytes", Plain),
    detail("elapsed_ms", "ttft_ms", Plain),
    detail("decision", "decision", Plain),
    detail("tier", "tier", Plain),
    detail("rewrite_kind", "rewrite", Plain),
    detail("tokens_before", "tokens_before", Plain),
    detail("tokens_after", "tokens_after", Plain),
    detail("body_bytes_saved", "bytes_saved", Plain),
    detail("rewrite_ratio_percent", "rewrite", Percent),
    detail("tool_outputs_condensed", "tools_condensed", Plain),
    detail("rehydrated_refs", "rehydrated", Plain),
    detail("pressure_band", "pressure", Plain),
    detail("self_check", "check", Plain),
    detail("exit", "exit", Plain),
    detail("attempts", "attempts", Plain),
    detail("lane", "lane", Plain),
    detail("hard_limit", "limit", Plain),
    detail("stage", "stage", Plain),
];
const fn detail(
    key: &'static str,
    label: &'static str,
    format: OperationalDetailFormat,
) -> OperationalDetailSpec {
    OperationalDetailSpec { key, label, format }
}

pub fn operational_detail_spec(index: i64) -> Result<&'static OperationalDetailSpec, MojoError> {
    usize::try_from(index)
        .ok()
        .and_then(|index| DETAILS.get(index))
        .ok_or(MojoError::InvalidInput)
}
