use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use crate::upstream::runtime_connection_value_tokens;
use crate::{
    RuntimeHttpErrorAction, RuntimeHttpErrorClass, RuntimeSseEventStream, RuntimeTokenUsage,
};

/// Planned outcome for a buffered Responses attempt before commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeResponsesPrecommitAttemptPlan {
    Success { note_auth_failure: bool },
    AuthFailed,
    QuotaBlocked,
    RateLimited,
    Overloaded,
    PreviousResponseNotFound,
}

/// Plans one buffered Responses failure without touching affinity or runtime state.
pub fn runtime_responses_precommit_attempt_plan(
    status: u16,
    error_class: RuntimeHttpErrorClass,
    error_action: RuntimeHttpErrorAction,
    retryable_previous: bool,
    token_invalidated: bool,
    committed: bool,
) -> RuntimeResponsesPrecommitAttemptPlan {
    use RuntimeResponsesPrecommitAttemptPlan::*;

    if committed {
        return Success {
            note_auth_failure: false,
        };
    }
    if status == 401 {
        return AuthFailed;
    }
    match (error_class, error_action) {
        (RuntimeHttpErrorClass::Quota, RuntimeHttpErrorAction::RotateProfile) => QuotaBlocked,
        (RuntimeHttpErrorClass::RateLimited, RuntimeHttpErrorAction::RetryProfile) => RateLimited,
        (_, RuntimeHttpErrorAction::RetryProfile)
        | (RuntimeHttpErrorClass::ProfileUnavailable, RuntimeHttpErrorAction::RotateProfile) => {
            Overloaded
        }
        _ if retryable_previous => PreviousResponseNotFound,
        _ => Success {
            note_auth_failure: token_invalidated,
        },
    }
}

/// Plans the terminal outcome for a standard or compact buffered response.
/// Rust keeps ownership of the response body and applies this decision to the
/// route-specific attempt state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeResponseForwardingAttemptPlan {
    Success { note_auth_failure: bool },
    AuthFailed,
    ProfileUnavailable,
    QuotaRetry,
    RateLimited,
    Overloaded,
    PreviousResponseNotFound,
}

pub fn runtime_response_forwarding_attempt_plan(
    status: u16,
    error_class: RuntimeHttpErrorClass,
    error_action: RuntimeHttpErrorAction,
    retryable_previous: bool,
    token_invalidated: bool,
    committed: bool,
) -> RuntimeResponseForwardingAttemptPlan {
    use RuntimeResponseForwardingAttemptPlan::*;

    if committed {
        return Success {
            note_auth_failure: false,
        };
    }
    // Standard routes report a stale continuation before classifying other failures.
    if retryable_previous {
        return PreviousResponseNotFound;
    }
    if status == 401 {
        return AuthFailed;
    }
    match (error_class, error_action) {
        (RuntimeHttpErrorClass::ProfileUnavailable, RuntimeHttpErrorAction::RotateProfile) => {
            ProfileUnavailable
        }
        (RuntimeHttpErrorClass::Quota, RuntimeHttpErrorAction::RotateProfile) => QuotaRetry,
        (RuntimeHttpErrorClass::RateLimited, RuntimeHttpErrorAction::RetryProfile) => RateLimited,
        (
            RuntimeHttpErrorClass::Overload | RuntimeHttpErrorClass::TransientServer,
            RuntimeHttpErrorAction::RetryProfile,
        ) => Overloaded,
        _ => Success {
            note_auth_failure: token_invalidated,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeResponseForwardingBodyKind {
    Unary,
    Sse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeBufferedResponseMetadata<'a> {
    pub status: u16,
    pub content_type: Option<&'a str>,
    pub body_bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeSseForwardingCommitDetail {
    pub prelude_bytes: usize,
    pub response_id_count: usize,
}

pub fn should_skip_runtime_response_header(name: &str) -> bool {
    is_runtime_response_transport_header(name.trim())
}

pub(crate) fn is_runtime_response_transport_header(name: &str) -> bool {
    [
        "connection",
        "content-length",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
    ]
    .iter()
    .any(|header| name.eq_ignore_ascii_case(header))
}

pub fn runtime_forward_text_response_header(name: &str, value: &str) -> Option<(String, String)> {
    (!should_skip_runtime_response_header(name)).then(|| (name.to_string(), value.to_string()))
}

pub fn runtime_forward_binary_response_header(
    name: &str,
    value: &[u8],
) -> Option<(String, Vec<u8>)> {
    (!should_skip_runtime_response_header(name)).then(|| (name.to_string(), value.to_vec()))
}

pub fn runtime_forward_text_response_headers<'a>(
    headers: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<(String, String)> {
    let headers = headers.into_iter().collect::<Vec<_>>();
    let connection_tokens = headers
        .iter()
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("connection"))
        .flat_map(|(_, value)| runtime_connection_value_tokens(value))
        .collect::<Vec<_>>();
    headers
        .into_iter()
        .filter(|(name, _)| {
            !should_skip_runtime_response_header(name)
                && !connection_tokens
                    .iter()
                    .any(|token| token.eq_ignore_ascii_case(name.trim()))
        })
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

pub fn runtime_forward_binary_response_headers<'a>(
    headers: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Vec<(String, Vec<u8>)> {
    let headers = headers.into_iter().collect::<Vec<_>>();
    let connection_tokens = headers
        .iter()
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("connection"))
        .filter_map(|(_, value)| std::str::from_utf8(value).ok())
        .flat_map(runtime_connection_value_tokens)
        .collect::<Vec<_>>();
    headers
        .into_iter()
        .filter(|(name, _)| {
            !should_skip_runtime_response_header(name)
                && !connection_tokens
                    .iter()
                    .any(|token| token.eq_ignore_ascii_case(name.trim()))
        })
        .map(|(name, value)| (name.to_owned(), value.to_vec()))
        .collect()
}

pub fn runtime_response_content_type_from_binary_headers<'a>(
    headers: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Option<&'a str> {
    headers
        .into_iter()
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("content-type"))
        .filter_map(|(_, value)| std::str::from_utf8(value).ok())
        .map(str::trim)
        .find(|value| !value.is_empty())
}

pub fn runtime_response_forwarding_body_kind(
    content_type: Option<&str>,
) -> RuntimeResponseForwardingBodyKind {
    if runtime_response_content_type_is_sse(content_type) {
        RuntimeResponseForwardingBodyKind::Sse
    } else {
        RuntimeResponseForwardingBodyKind::Unary
    }
}

pub fn runtime_response_content_type_is_sse(content_type: Option<&str>) -> bool {
    const SSE_MIME: &[u8] = b"text/event-stream";
    content_type.is_some_and(|value| {
        value
            .as_bytes()
            .windows(SSE_MIME.len())
            .any(|part| part.eq_ignore_ascii_case(SSE_MIME))
    })
}

/// Keep Responses precommit inspection when a streaming request receives no MIME
/// declaration. Explicit response types stay authoritative; headers are unmodified.
pub fn runtime_responses_should_inspect_sse(
    content_type: Option<&str>,
    request_streaming: bool,
) -> bool {
    content_type
        .filter(|value| !value.trim().is_empty())
        .map_or(request_streaming, |value| {
            runtime_response_content_type_is_sse(Some(value))
        })
}

pub fn runtime_response_header_value<'a>(
    headers: impl IntoIterator<Item = (&'a str, &'a str)>,
    name: &str,
) -> Option<String> {
    headers
        .into_iter()
        .find(|(header, _)| header.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

pub fn runtime_stream_response_should_flush_each_chunk<'a>(
    headers: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> bool {
    headers.into_iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("content-type")
            && runtime_response_content_type_is_sse(Some(value))
    })
}

pub fn runtime_buffered_response_metadata<'a>(
    status: u16,
    headers: impl IntoIterator<Item = (&'a str, &'a [u8])>,
    body_bytes: usize,
) -> RuntimeBufferedResponseMetadata<'a> {
    RuntimeBufferedResponseMetadata {
        status,
        content_type: runtime_response_content_type_from_binary_headers(headers),
        body_bytes,
    }
}

pub fn runtime_sse_forwarding_commit_detail(
    prelude_bytes: usize,
    response_id_count: usize,
) -> RuntimeSseForwardingCommitDetail {
    RuntimeSseForwardingCommitDetail {
        prelude_bytes,
        response_id_count,
    }
}

pub fn runtime_token_usage_event_is_loggable(event_type: Option<&str>) -> bool {
    event_type.is_none_or(|event| event == "response.failed" || event.ends_with(".completed"))
}

/// Returns whether a Responses event marks the first model-generation phase.
///
/// Queueing, response headers, and time-to-first-token are intentionally excluded. The
/// returned boundary is used only for output-throughput timing; it does not affect commit or
/// retry decisions.
pub fn runtime_response_event_is_generation_start(event_type: Option<&str>) -> bool {
    matches!(
        event_type,
        Some(
            "response.output_text.delta"
                | "response.refusal.delta"
                | "response.reasoning_summary_text.delta"
                | "response.reasoning_text.delta"
                | "response.function_call_arguments.delta"
                | "response.mcp_call_arguments.delta"
                | "response.custom_tool_call_input.delta"
        )
    )
}

pub fn runtime_websocket_terminal_should_reset(
    event_type: Option<&str>,
    realtime_websocket: bool,
) -> bool {
    !realtime_websocket
        && matches!(
            event_type,
            Some("error" | "response.failed" | "response.incomplete")
        )
}

pub fn runtime_response_ids_should_record(precommit_hold: bool) -> bool {
    !precommit_hold
}

pub fn runtime_committed_previous_response_not_found(
    committed: bool,
    previous_response_not_found: bool,
) -> bool {
    committed && previous_response_not_found
}

pub fn runtime_response_generation_should_start(
    event_type: Option<&str>,
    already_started: bool,
) -> bool {
    !already_started && runtime_response_event_is_generation_start(event_type)
}

/// Measures elapsed generation time with a positive millisecond floor.
pub fn runtime_generation_elapsed_ms(started_at: Option<Instant>) -> Option<u64> {
    started_at.and_then(|started_at| started_at.elapsed().as_millis().max(1).try_into().ok())
}

/// Throttles cumulative output-token snapshots before logging them for live viewers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeTokenUsageProgress {
    last_output_tokens: Option<u64>,
    last_logged_at: Option<Instant>,
}

impl RuntimeTokenUsageProgress {
    /// Returns a new positive cumulative snapshot at most four times per second.
    pub fn observe(
        &mut self,
        usage: RuntimeTokenUsage,
        observed_at: Instant,
    ) -> Option<RuntimeTokenUsage> {
        if usage.output_tokens <= self.last_output_tokens.unwrap_or_default() {
            return None;
        }
        self.last_output_tokens = Some(usage.output_tokens);
        if self.last_logged_at.is_some_and(|last| {
            observed_at.saturating_duration_since(last) < Duration::from_millis(250)
        }) {
            return None;
        }
        self.last_logged_at = Some(observed_at);
        Some(usage)
    }
}

pub fn runtime_token_usage_event_is_live(
    event_type: Option<&str>,
    token_usage: Option<RuntimeTokenUsage>,
) -> bool {
    token_usage.is_some_and(|usage| usage.output_tokens > 0)
        && runtime_response_event_is_generation_start(event_type)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeSseTapEffect {
    RememberResponseIds {
        response_ids: Vec<String>,
        turn_state: Option<String>,
    },
    ClearDeadResponseBindings {
        response_ids: Vec<String>,
    },
    LogTokenUsage(RuntimeTokenUsage),
    LogTokenUsageProgress {
        usage: RuntimeTokenUsage,
        generation_ms: u64,
    },
    LogTokenUsageWithGeneration {
        usage: RuntimeTokenUsage,
        generation_ms: u64,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct RuntimeSseTapStateInit<'a> {
    pub remembered_response_ids: &'a [String],
    pub request_previous_response_id: Option<&'a str>,
    pub turn_state: Option<&'a str>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeSseTapState {
    stream: RuntimeSseEventStream,
    remembered_response_ids: BTreeSet<String>,
    response_ids_with_turn_state: BTreeSet<String>,
    logged_token_usage: BTreeSet<RuntimeTokenUsage>,
    output_token_usage_progress: RuntimeTokenUsageProgress,
    generation_started_at: Option<Instant>,
    turn_state: Option<String>,
    request_previous_response_id: Option<String>,
}

impl RuntimeSseTapState {
    pub fn new(init: RuntimeSseTapStateInit<'_>) -> Self {
        Self {
            remembered_response_ids: init.remembered_response_ids.iter().cloned().collect(),
            response_ids_with_turn_state: init
                .turn_state
                .map(|_| init.remembered_response_ids.iter().cloned().collect())
                .unwrap_or_default(),
            turn_state: init.turn_state.map(str::to_string),
            request_previous_response_id: init.request_previous_response_id.map(str::to_string),
            ..Self::default()
        }
    }

    pub fn observe_chunk(&mut self, chunk: &[u8]) -> Vec<RuntimeSseTapEffect> {
        let mut effects = Vec::new();
        let mut stream = std::mem::take(&mut self.stream);
        stream.consume_chunk(chunk, |event| {
            self.observe_stream_event(event, &mut effects);
        });
        self.stream = stream;
        effects
    }

    pub fn finish_pending(&mut self) -> Vec<RuntimeSseTapEffect> {
        let mut effects = Vec::new();
        let mut stream = std::mem::take(&mut self.stream);
        stream.finish_pending(|event| {
            self.observe_stream_event(event, &mut effects);
        });
        self.stream = stream;
        effects
    }

    fn observe_stream_event(
        &mut self,
        event: crate::RuntimeParsedSseEvent,
        effects: &mut Vec<RuntimeSseTapEffect>,
    ) {
        if let Some(turn_state) = event.turn_state {
            self.turn_state = Some(turn_state);
        }
        self.remember_response_ids(&event.response_ids, effects);
        if event.previous_response_not_found {
            effects.push(RuntimeSseTapEffect::ClearDeadResponseBindings {
                response_ids: self.dead_chain_response_ids(),
            });
        }
        let event_type = event.event_type.as_deref();
        let generating = runtime_response_event_is_generation_start(event_type);
        if generating && self.generation_started_at.is_none() {
            self.generation_started_at = Some(Instant::now());
        }
        let final_generation_ms = (event_type == Some("response.completed"))
            .then(|| runtime_generation_elapsed_ms(self.generation_started_at))
            .flatten();
        if generating
            && let Some(token_usage) = event.token_usage.filter(|usage| usage.output_tokens > 0)
            && let Some(token_usage) = self
                .output_token_usage_progress
                .observe(token_usage, Instant::now())
            && let Some(generation_ms) = runtime_generation_elapsed_ms(self.generation_started_at)
        {
            effects.push(RuntimeSseTapEffect::LogTokenUsageProgress {
                usage: token_usage,
                generation_ms,
            });
        }
        if runtime_token_usage_event_is_loggable(event_type)
            && let Some(token_usage) = event.token_usage
        {
            self.log_token_usage(token_usage, final_generation_ms, effects);
        }
    }

    fn remember_response_ids(
        &mut self,
        response_ids: &[String],
        effects: &mut Vec<RuntimeSseTapEffect>,
    ) {
        let turn_state = self.turn_state.as_ref();
        let mut fresh_ids = Vec::new();
        for response_id in response_ids {
            if self.remembered_response_ids.contains(response_id.as_str()) {
                continue;
            }
            self.remembered_response_ids.insert(response_id.clone());
            if turn_state.is_some() {
                self.response_ids_with_turn_state
                    .insert(response_id.clone());
            }
            fresh_ids.push(response_id.clone());
        }

        if !fresh_ids.is_empty() {
            effects.push(RuntimeSseTapEffect::RememberResponseIds {
                response_ids: fresh_ids,
                turn_state: turn_state.cloned(),
            });
        }
        if let Some(turn_state) = turn_state
            && self.response_ids_with_turn_state.len() < self.remembered_response_ids.len()
        {
            let response_ids: Vec<_> = self
                .remembered_response_ids
                .difference(&self.response_ids_with_turn_state)
                .cloned()
                .collect();
            self.response_ids_with_turn_state
                .extend(response_ids.iter().cloned());
            effects.push(RuntimeSseTapEffect::RememberResponseIds {
                response_ids,
                turn_state: Some(turn_state.clone()),
            });
        }
    }

    fn dead_chain_response_ids(&self) -> Vec<String> {
        let mut dead_response_ids = self
            .remembered_response_ids
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        if let Some(previous_response_id) = self.request_previous_response_id.as_deref() {
            dead_response_ids.push(previous_response_id.to_string());
        }
        dead_response_ids
    }

    fn log_token_usage(
        &mut self,
        token_usage: RuntimeTokenUsage,
        generation_ms: Option<u64>,
        effects: &mut Vec<RuntimeSseTapEffect>,
    ) {
        if !self.logged_token_usage.insert(token_usage) {
            return;
        }
        if let Some(generation_ms) = generation_ms {
            effects.push(RuntimeSseTapEffect::LogTokenUsageWithGeneration {
                usage: token_usage,
                generation_ms,
            });
        } else {
            effects.push(RuntimeSseTapEffect::LogTokenUsage(token_usage));
        }
    }
}

#[cfg(test)]
#[path = "response_forwarding/classifier_tests.rs"]
mod classifier_tests;

#[cfg(test)]
#[path = "../tests/src/response_forwarding.rs"]
mod tests;
