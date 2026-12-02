use super::{KernelError, OperationalDetailFormat, OperationalDetailSpec};

use OperationalDetailFormat::{Endpoint, Percent, Plain};

const PROFILE: OperationalDetailSpec = detail("profile", "profile", Plain);
const ROUTE: OperationalDetailSpec = detail("route", "route", Plain);
const PROVIDER: OperationalDetailSpec = detail("provider", "provider", Plain);
const MODEL: OperationalDetailSpec = detail("model", "model", Plain);
const FROM_MODEL: OperationalDetailSpec = detail("from_model", "from", Plain);
const TO_MODEL: OperationalDetailSpec = detail("to_model", "to", Plain);
const EFFORT: OperationalDetailSpec = detail("effort", "effort", Plain);
const TRANSPORT: OperationalDetailSpec = detail("transport", "transport", Plain);
const METHOD: OperationalDetailSpec = detail("method", "method", Plain);
const COMMAND: OperationalDetailSpec = detail("command", "command", Plain);
const CWD: OperationalDetailSpec = detail("cwd", "cwd", Plain);
const ARG_COUNT: OperationalDetailSpec = detail("arg_count", "args", Plain);
const ENV_COUNT: OperationalDetailSpec = detail("env_count", "env", Plain);
const STDIN_BYTES: OperationalDetailSpec = detail("stdin_bytes", "stdin_bytes", Plain);
const TIMEOUT_MS: OperationalDetailSpec = detail("timeout_ms", "timeout_ms", Plain);
const PATH: OperationalDetailSpec = detail("path", "path", Endpoint);
const URL: OperationalDetailSpec = detail("url", "path", Endpoint);
const TOOL_SURFACE: OperationalDetailSpec = detail("tool_surface", "tools", Plain);
const CONTINUATION: OperationalDetailSpec = detail("continuation", "continuation", Plain);
const STATUS: OperationalDetailSpec = detail("status", "status", Plain);
const CLASS: OperationalDetailSpec = detail("class", "class", Plain);
const EVENT_TYPE: OperationalDetailSpec = detail("event_type", "event", Plain);
const STATE: OperationalDetailSpec = detail("state", "state", Plain);
const CODE: OperationalDetailSpec = detail("code", "code", Plain);
const REASON: OperationalDetailSpec = detail("reason", "reason", Plain);
const ELAPSED_LATENCY: OperationalDetailSpec = detail("elapsed_ms", "latency_ms", Plain);
const DURATION_MS: OperationalDetailSpec = detail("duration_ms", "duration_ms", Plain);
const EXIT_CODE: OperationalDetailSpec = detail("exit_code", "exit", Plain);
const EXIT_STATUS: OperationalDetailSpec = detail("exit_status", "exit", Plain);
const OUTCOME: OperationalDetailSpec = detail("outcome", "outcome", Plain);
const ACTIVE: OperationalDetailSpec = detail("active", "active", Plain);
const LIMIT: OperationalDetailSpec = detail("limit", "limit", Plain);
const COUNT: OperationalDetailSpec = detail("count", "count", Plain);
const DROPPED: OperationalDetailSpec = detail("dropped", "dropped", Plain);
const QUOTA_BAND: OperationalDetailSpec = detail("quota_band", "band", Plain);
const FIVE_HOUR_REMAINING: OperationalDetailSpec = detail("five_hour_remaining", "5h", Percent);
const WEEKLY_REMAINING: OperationalDetailSpec = detail("weekly_remaining", "week", Percent);
const UNTIL: OperationalDetailSpec = detail("until", "until", Plain);
const ATTEMPT: OperationalDetailSpec = detail("attempt", "attempt", Plain);
const RETRY_INDEX: OperationalDetailSpec = detail("retry_index", "retry", Plain);
const SECONDS: OperationalDetailSpec = detail("seconds", "backoff_s", Plain);
const SCORE: OperationalDetailSpec = detail("score", "score", Plain);
const DELTA: OperationalDetailSpec = detail("delta", "delta", Plain);
const CHUNKS: OperationalDetailSpec = detail("chunks", "chunks", Plain);
const BYTES: OperationalDetailSpec = detail("bytes", "bytes", Plain);
const ELAPSED_TTFT: OperationalDetailSpec = detail("elapsed_ms", "ttft_ms", Plain);
const DECISION: OperationalDetailSpec = detail("decision", "decision", Plain);
const TIER: OperationalDetailSpec = detail("tier", "tier", Plain);
const REWRITE_KIND: OperationalDetailSpec = detail("rewrite_kind", "rewrite", Plain);
const TOKENS_BEFORE: OperationalDetailSpec = detail("tokens_before", "tokens_before", Plain);
const TOKENS_AFTER: OperationalDetailSpec = detail("tokens_after", "tokens_after", Plain);
const BODY_BYTES_SAVED: OperationalDetailSpec = detail("body_bytes_saved", "bytes_saved", Plain);
const REWRITE_RATIO: OperationalDetailSpec = detail("rewrite_ratio_percent", "rewrite", Percent);
const TOOL_OUTPUTS_CONDENSED: OperationalDetailSpec =
    detail("tool_outputs_condensed", "tools_condensed", Plain);
const REHYDRATED_REFS: OperationalDetailSpec = detail("rehydrated_refs", "rehydrated", Plain);
const PRESSURE_BAND: OperationalDetailSpec = detail("pressure_band", "pressure", Plain);
const SELF_CHECK: OperationalDetailSpec = detail("self_check", "check", Plain);
const EXIT: OperationalDetailSpec = detail("exit", "exit", Plain);
const ATTEMPTS: OperationalDetailSpec = detail("attempts", "attempts", Plain);
const LANE: OperationalDetailSpec = detail("lane", "lane", Plain);
const HARD_LIMIT: OperationalDetailSpec = detail("hard_limit", "limit", Plain);
const STAGE: OperationalDetailSpec = detail("stage", "stage", Plain);

const fn detail(
    key: &'static str,
    label: &'static str,
    format: OperationalDetailFormat,
) -> OperationalDetailSpec {
    OperationalDetailSpec { key, label, format }
}

pub fn operational_event_detail_plan(
    source: &str,
    first_local_chunk: bool,
) -> Result<&'static [OperationalDetailSpec], KernelError> {
    if source.is_empty() || source.len() > 65_536 {
        return Err(KernelError::InvalidInput);
    }
    Ok(match (source, first_local_chunk) {
        ("request" | "model" | "route" | "mcp" | "agent" | "tool" | "event", _) => &[
            PROFILE,
            ROUTE,
            PROVIDER,
            MODEL,
            FROM_MODEL,
            TO_MODEL,
            EFFORT,
            TRANSPORT,
            METHOD,
            COMMAND,
            CWD,
            ARG_COUNT,
            ENV_COUNT,
            STDIN_BYTES,
            TIMEOUT_MS,
            PATH,
            URL,
            TOOL_SURFACE,
            CONTINUATION,
            STATUS,
            CLASS,
            EVENT_TYPE,
            STATE,
            CODE,
            REASON,
            ELAPSED_LATENCY,
            DURATION_MS,
            EXIT_CODE,
            EXIT_STATUS,
            OUTCOME,
            ACTIVE,
            LIMIT,
            COUNT,
            DROPPED,
        ],
        ("quota", _) => &[
            PROFILE,
            ROUTE,
            QUOTA_BAND,
            FIVE_HOUR_REMAINING,
            WEEKLY_REMAINING,
            REASON,
            UNTIL,
        ],
        ("retry" | "backoff", _) => &[
            PROFILE,
            ROUTE,
            PROVIDER,
            REASON,
            CLASS,
            ATTEMPT,
            RETRY_INDEX,
            SECONDS,
            UNTIL,
        ],
        ("health", _) => &[PROFILE, ROUTE, SCORE, DELTA, REASON],
        ("upstream", _) => &[
            PROFILE,
            ROUTE,
            TRANSPORT,
            METHOD,
            URL,
            STATUS,
            ELAPSED_LATENCY,
            REASON,
        ],
        ("smart", _) => &[
            PROFILE,
            ROUTE,
            DECISION,
            TIER,
            REWRITE_KIND,
            TOKENS_BEFORE,
            TOKENS_AFTER,
            BODY_BYTES_SAVED,
            REWRITE_RATIO,
            TOOL_OUTPUTS_CONDENSED,
            REHYDRATED_REFS,
            PRESSURE_BAND,
            SELF_CHECK,
            REASON,
        ],
        ("compact", _) => &[
            PROFILE,
            ROUTE,
            PROVIDER,
            STATUS,
            DECISION,
            EXIT,
            REASON,
            ATTEMPTS,
            ELAPSED_LATENCY,
        ],
        ("load", _) => &[ROUTE, LANE, PROFILE, ACTIVE, LIMIT, HARD_LIMIT, REASON],
        ("terminal" | "error", _) => &[
            PROFILE,
            ROUTE,
            TRANSPORT,
            STAGE,
            EVENT_TYPE,
            STATUS,
            CLASS,
            REASON,
            OUTCOME,
            EXIT_CODE,
            EXIT_STATUS,
            DROPPED,
        ],
        ("stream" | "response", true) => &STREAM_TTFT,
        ("stream" | "response", false) => &STREAM_LATENCY,
        _ => &[],
    })
}

const STREAM_TTFT: [OperationalDetailSpec; 8] = stream_details(ELAPSED_TTFT);
const STREAM_LATENCY: [OperationalDetailSpec; 8] = stream_details(ELAPSED_LATENCY);

const fn stream_details(elapsed_detail: OperationalDetailSpec) -> [OperationalDetailSpec; 8] {
    [
        PROFILE,
        ROUTE,
        TRANSPORT,
        elapsed_detail,
        CHUNKS,
        BYTES,
        STATUS,
        EVENT_TYPE,
    ]
}
