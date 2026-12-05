use super::{
    RuntimeTokenUsage, extract_runtime_proxy_previous_response_message_from_value,
    extract_runtime_response_ids_from_value, extract_runtime_token_usage_from_value,
    extract_runtime_turn_state_from_value, runtime_proxy_value_is_invalid_previous_response_id,
    runtime_response_event_type_from_value,
};
use crate::{
    RuntimeHttpErrorAction, RuntimeHttpErrorClass, RuntimeHttpErrorPhase,
    runtime_stream_error_policy_from_value,
};
use prodex_kernel::runtime_sse_chunk::{
    SSE_INVALID_DATA_MARKER, SseEventStateAction, SseEventStateOperation, sse_event_state_action,
};
use std::time::Duration;

const RUNTIME_SSE_OBSERVATION_MAX_BYTES: usize = 4 * 1024 * 1024;

/// Skips one UTF-8 BOM at offset zero. Forward the original bytes to the client.
pub fn runtime_sse_without_initial_bom(stream: &[u8]) -> &[u8] {
    stream.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(stream)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeParsedSseEvent {
    pub quota_blocked: bool,
    pub rate_limited: bool,
    pub overloaded: bool,
    pub previous_response_not_found: bool,
    pub invalid_previous_response_id: bool,
    pub response_ids: Vec<String>,
    pub event_type: Option<String>,
    pub turn_state: Option<String>,
    pub token_usage: Option<RuntimeTokenUsage>,
    pub retry_after: Option<Duration>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeSseInspectionProgress {
    Hold {
        response_ids: Vec<String>,
        turn_state: Option<String>,
    },
    Commit {
        response_ids: Vec<String>,
        turn_state: Option<String>,
    },
    QuotaBlocked,
    RateLimited {
        retry_after: Option<Duration>,
    },
    Overloaded,
    PreviousResponseNotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeSseLineKind {
    Blank,
    Ignore,
    Data,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeSseLinePlan {
    pub kind: RuntimeSseLineKind,
    pub value_start: usize,
    pub value_end: usize,
}

pub fn runtime_sse_line_plan(line: &[u8]) -> RuntimeSseLinePlan {
    let end = line
        .iter()
        .rposition(|&byte| !matches!(byte, b'\r' | b'\n'))
        .map_or(0, |index| index + 1);
    let field = &line[..end];
    let (kind, value_start) = match field {
        b"" => (RuntimeSseLineKind::Blank, end),
        b"data" => (RuntimeSseLineKind::Data, end),
        [b'd', b'a', b't', b'a', b':', payload @ ..] => {
            let start = b"data:".len() + usize::from(payload.first() == Some(&b' '));
            (RuntimeSseLineKind::Data, start)
        }
        _ => (RuntimeSseLineKind::Ignore, end),
    };
    RuntimeSseLinePlan {
        kind,
        value_start,
        value_end: end,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeSseEventBytePlan {
    pub next_bytes: usize,
    pub exceeds_limit: bool,
}

pub fn runtime_sse_event_byte_plan(
    current_bytes: usize,
    data_bytes: usize,
    max_bytes: usize,
) -> RuntimeSseEventBytePlan {
    let next_bytes = (current_bytes as u64)
        .saturating_add(data_bytes as u64)
        .saturating_add(1);
    RuntimeSseEventBytePlan {
        next_bytes: usize::try_from(next_bytes).unwrap_or(usize::MAX),
        exceeds_limit: next_bytes > max_bytes as u64,
    }
}

fn runtime_sse_inspection_step(
    committed: bool,
    event: &RuntimeParsedSseEvent,
    precommit_hold: bool,
) -> (Option<RuntimeSseInspectionProgress>, bool) {
    if committed {
        return (None, true);
    }
    let terminal = if event.quota_blocked {
        Some(RuntimeSseInspectionProgress::QuotaBlocked)
    } else if event.rate_limited {
        Some(RuntimeSseInspectionProgress::RateLimited {
            retry_after: event.retry_after,
        })
    } else if event.overloaded {
        Some(RuntimeSseInspectionProgress::Overloaded)
    } else if event.previous_response_not_found {
        Some(RuntimeSseInspectionProgress::PreviousResponseNotFound)
    } else {
        None
    };
    let committed = terminal.is_none() && !precommit_hold;
    (terminal, committed)
}

fn runtime_sse_emit_event<F>(data_lines: &mut Vec<String>, on_event: &mut F)
where
    F: FnMut(RuntimeParsedSseEvent),
{
    match sse_event_state_action(data_lines, SseEventStateOperation::Emit, true)
        .expect("SSE buffered-event state returned invalid output")
    {
        SseEventStateAction::Empty => {}
        SseEventStateAction::Discard => data_lines.clear(),
        SseEventStateAction::Emit => {
            on_event(parse_runtime_sse_event(data_lines));
            data_lines.clear();
        }
        _ => unreachable!("validated kernel SSE emission state"),
    }
}

fn runtime_sse_mark_invalid_event(data_lines: &mut Vec<String>) {
    data_lines.clear();
    data_lines.push(SSE_INVALID_DATA_MARKER.to_string());
}

fn runtime_sse_append_line_bytes(line: &mut Vec<u8>, bytes: &[u8]) {
    let remaining = RUNTIME_SSE_OBSERVATION_MAX_BYTES
        .saturating_add(1)
        .saturating_sub(line.len());
    line.extend_from_slice(&bytes[..bytes.len().min(remaining)]);
}

fn runtime_sse_event_bytes_from_data_lines(data_lines: &mut Vec<String>) -> usize {
    if data_lines
        .first()
        .is_some_and(|line| line == SSE_INVALID_DATA_MARKER)
    {
        return 0;
    }
    let event_bytes = data_lines.iter().try_fold(0, |current_bytes, data| {
        let data_bytes = data.len().saturating_add(std::mem::size_of::<String>());
        let plan = runtime_sse_event_byte_plan(
            current_bytes,
            data_bytes,
            RUNTIME_SSE_OBSERVATION_MAX_BYTES,
        );
        (!plan.exceeds_limit).then_some(plan.next_bytes)
    });
    match event_bytes {
        Some(event_bytes) => event_bytes,
        None => {
            runtime_sse_mark_invalid_event(data_lines);
            0
        }
    }
}

fn runtime_sse_finish_line<F>(
    line: &mut Vec<u8>,
    data_lines: &mut Vec<String>,
    first_line_finished: &mut bool,
    event_bytes: &mut usize,
    on_event: &mut F,
) where
    F: FnMut(RuntimeParsedSseEvent),
{
    let parser_line = if std::mem::replace(first_line_finished, true) {
        line.as_slice()
    } else {
        runtime_sse_without_initial_bom(line)
    };
    let plan = runtime_sse_line_plan(parser_line);
    if line.len() > RUNTIME_SSE_OBSERVATION_MAX_BYTES {
        if plan.kind == RuntimeSseLineKind::Data {
            runtime_sse_mark_invalid_event(data_lines);
            *event_bytes = 0;
        }
    } else if plan.kind == RuntimeSseLineKind::Blank {
        runtime_sse_emit_event(data_lines, on_event);
        *event_bytes = 0;
    } else if plan.kind == RuntimeSseLineKind::Data {
        let text = std::str::from_utf8(&parser_line[plan.value_start..plan.value_end]);
        match sse_event_state_action(
            data_lines,
            SseEventStateOperation::IncomingData,
            text.is_ok(),
        )
        .expect("SSE incoming data state returned invalid output")
        {
            SseEventStateAction::AppendIncoming => {
                let text = text.expect("validated kernel incoming UTF-8 state");
                let data_bytes = text.len().saturating_add(std::mem::size_of::<String>());
                let byte_plan = runtime_sse_event_byte_plan(
                    *event_bytes,
                    data_bytes,
                    RUNTIME_SSE_OBSERVATION_MAX_BYTES,
                );
                if byte_plan.exceeds_limit {
                    runtime_sse_mark_invalid_event(data_lines);
                    *event_bytes = 0;
                } else {
                    *event_bytes = byte_plan.next_bytes;
                    data_lines.push(text.to_owned());
                }
            }
            SseEventStateAction::IgnoreIncoming => {}
            SseEventStateAction::MarkInvalid => {
                runtime_sse_mark_invalid_event(data_lines);
                *event_bytes = 0;
            }
            _ => unreachable!("validated kernel SSE incoming-data state"),
        }
    }
    line.clear();
}

/// Parses an SSE stream incrementally, including a BOM split across input chunks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeSseEventStream {
    line: Vec<u8>,
    data_lines: Vec<String>,
    event_bytes: usize,
    first_line_finished: bool,
}

impl RuntimeSseEventStream {
    pub fn consume_chunk<F>(&mut self, chunk: &[u8], on_event: F)
    where
        F: FnMut(RuntimeParsedSseEvent),
    {
        runtime_sse_consume_lines(
            &mut self.line,
            &mut self.data_lines,
            &mut self.first_line_finished,
            &mut self.event_bytes,
            chunk,
            on_event,
        );
    }

    /// Flushes pending data at EOF, including a final event without a blank line.
    pub fn finish_pending<F>(&mut self, on_event: F)
    where
        F: FnMut(RuntimeParsedSseEvent),
    {
        runtime_sse_flush_pending(
            &mut self.line,
            &mut self.data_lines,
            &mut self.first_line_finished,
            &mut self.event_bytes,
            on_event,
        );
    }
}

pub fn runtime_sse_consume_chunk<F>(
    line: &mut Vec<u8>,
    data_lines: &mut Vec<String>,
    chunk: &[u8],
    on_event: F,
) where
    F: FnMut(RuntimeParsedSseEvent),
{
    let mut first_line_finished = true;
    let mut event_bytes = runtime_sse_event_bytes_from_data_lines(data_lines);
    runtime_sse_consume_lines(
        line,
        data_lines,
        &mut first_line_finished,
        &mut event_bytes,
        chunk,
        on_event,
    );
}

fn runtime_sse_consume_lines<F>(
    line: &mut Vec<u8>,
    data_lines: &mut Vec<String>,
    first_line_finished: &mut bool,
    event_bytes: &mut usize,
    chunk: &[u8],
    mut on_event: F,
) where
    F: FnMut(RuntimeParsedSseEvent),
{
    let mut cursor = 0;
    while cursor < chunk.len() {
        let plan = prodex_kernel::runtime_sse_chunk::newline_plan(&chunk[cursor..])
            .expect("kernel SSE chunk boundary scanner returned invalid output");
        let consumed = plan.consumed;
        let mut start = 0;
        for end in plan.newlines {
            runtime_sse_append_line_bytes(line, &chunk[cursor + start..cursor + end + 1]);
            runtime_sse_finish_line(
                line,
                data_lines,
                first_line_finished,
                event_bytes,
                &mut on_event,
            );
            start = end + 1;
        }
        runtime_sse_append_line_bytes(line, &chunk[cursor + start..cursor + consumed]);
        cursor += consumed;
    }
}

pub fn runtime_sse_finish_pending<F>(line: &mut Vec<u8>, data_lines: &mut Vec<String>, on_event: F)
where
    F: FnMut(RuntimeParsedSseEvent),
{
    let mut first_line_finished = true;
    let mut event_bytes = runtime_sse_event_bytes_from_data_lines(data_lines);
    runtime_sse_flush_pending(
        line,
        data_lines,
        &mut first_line_finished,
        &mut event_bytes,
        on_event,
    );
}

fn runtime_sse_flush_pending<F>(
    line: &mut Vec<u8>,
    data_lines: &mut Vec<String>,
    first_line_finished: &mut bool,
    event_bytes: &mut usize,
    mut on_event: F,
) where
    F: FnMut(RuntimeParsedSseEvent),
{
    if !line.is_empty() {
        runtime_sse_finish_line(
            line,
            data_lines,
            first_line_finished,
            event_bytes,
            &mut on_event,
        );
    }
    runtime_sse_emit_event(data_lines, &mut on_event);
    *event_bytes = 0;
}

pub fn inspect_runtime_sse_buffer(buffered: &[u8]) -> RuntimeSseInspectionProgress {
    inspect_runtime_sse_buffer_with_eof(buffered, false)
}

pub fn inspect_runtime_sse_buffer_at_eof(buffered: &[u8]) -> RuntimeSseInspectionProgress {
    inspect_runtime_sse_buffer_with_eof(buffered, true)
}

fn inspect_runtime_sse_buffer_with_eof(
    buffered: &[u8],
    at_eof: bool,
) -> RuntimeSseInspectionProgress {
    let mut stream = RuntimeSseEventStream::default();
    let mut state = RuntimeSseInspectionState::default();
    let mut terminal = None;
    stream.consume_chunk(buffered, |event| {
        record_runtime_sse_inspection_event(&mut state, &mut terminal, event);
    });
    if at_eof && terminal.is_none() {
        stream.finish_pending(|event| {
            record_runtime_sse_inspection_event(&mut state, &mut terminal, event);
        });
    }
    terminal.unwrap_or_else(|| state.progress())
}

#[derive(Default)]
struct RuntimeSseInspectionState {
    response_ids: Vec<String>,
    saw_commit_ready_event: bool,
    turn_state: Option<String>,
}

impl RuntimeSseInspectionState {
    fn observe(&mut self, event: RuntimeParsedSseEvent) -> Option<RuntimeSseInspectionProgress> {
        let precommit_hold = event
            .event_type
            .as_deref()
            .is_some_and(crate::runtime_proxy_precommit_hold_event_kind);
        let (terminal, committed) =
            runtime_sse_inspection_step(self.saw_commit_ready_event, &event, precommit_hold);
        if terminal.is_some() {
            return terminal;
        }
        // Empty ID events leave the sorted state unchanged.
        if !event.response_ids.is_empty() {
            let borrowed = self
                .response_ids
                .iter()
                .chain(event.response_ids.iter())
                .map(String::as_str)
                .collect::<Vec<_>>();
            let selected = prodex_kernel::runtime_sse_chunk::response_id_sort_unique(&borrowed)
                .expect("SSE response-ID ordering failed");
            let sorted = selected
                .into_iter()
                .map(|index| borrowed[index].to_owned())
                .collect::<Vec<_>>();
            self.response_ids = sorted;
        }
        if event.turn_state.is_some() {
            self.turn_state = event.turn_state;
        }
        self.saw_commit_ready_event = committed;
        None
    }

    fn progress(self) -> RuntimeSseInspectionProgress {
        if self.saw_commit_ready_event {
            RuntimeSseInspectionProgress::Commit {
                response_ids: self.response_ids,
                turn_state: self.turn_state,
            }
        } else {
            RuntimeSseInspectionProgress::Hold {
                response_ids: self.response_ids,
                turn_state: self.turn_state,
            }
        }
    }
}

fn record_runtime_sse_inspection_event(
    state: &mut RuntimeSseInspectionState,
    terminal: &mut Option<RuntimeSseInspectionProgress>,
    event: RuntimeParsedSseEvent,
) {
    if terminal.is_none() {
        *terminal = state.observe(event);
    }
}

pub fn parse_runtime_sse_payload(data_lines: &[String]) -> Option<serde_json::Value> {
    if sse_event_state_action(data_lines, SseEventStateOperation::ParsePayload, true)
        .expect("SSE payload gate returned invalid output")
        != SseEventStateAction::Emit
    {
        return None;
    }

    let payload = prodex_kernel::runtime_sse_chunk::payload_text(data_lines)
        .expect("kernel SSE payload assembler returned an invalid output");
    serde_json::from_str::<serde_json::Value>(&payload).ok()
}

pub fn parse_runtime_sse_event(data_lines: &[String]) -> RuntimeParsedSseEvent {
    let Some(value) = parse_runtime_sse_payload(data_lines) else {
        return RuntimeParsedSseEvent::default();
    };

    let error_policy =
        runtime_stream_error_policy_from_value(&value, RuntimeHttpErrorPhase::PreCommit);
    // Rust maps typed error tags into the ABI; kernel exclusively owns the
    // rotate/retry-class matrix and its three precommit terminal flags.
    let class_tag = match error_policy.class {
        RuntimeHttpErrorClass::Other => 0,
        RuntimeHttpErrorClass::Quota => 1,
        RuntimeHttpErrorClass::RateLimited => 2,
        RuntimeHttpErrorClass::ProfileUnavailable => 3,
        RuntimeHttpErrorClass::Overload => 4,
        RuntimeHttpErrorClass::TransientServer => 5,
    };
    let action_tag = match error_policy.action {
        RuntimeHttpErrorAction::PassThrough => 0,
        RuntimeHttpErrorAction::RotateProfile => 1,
        RuntimeHttpErrorAction::RetryProfile => 2,
    };
    let flags = prodex_kernel::runtime_sse_chunk::failure_flags(class_tag, action_tag)
        .expect("kernel SSE failure action matrix returned invalid output");
    RuntimeParsedSseEvent {
        quota_blocked: flags.quota_blocked,
        rate_limited: flags.rate_limited,
        overloaded: flags.overloaded,
        previous_response_not_found: extract_runtime_proxy_previous_response_message_from_value(
            &value,
        )
        .is_some(),
        invalid_previous_response_id: runtime_proxy_value_is_invalid_previous_response_id(&value),
        response_ids: extract_runtime_response_ids_from_value(&value),
        event_type: runtime_response_event_type_from_value(&value),
        turn_state: extract_runtime_turn_state_from_value(&value),
        token_usage: extract_runtime_token_usage_from_value(&value),
        retry_after: error_policy.retry_after,
    }
}

/// Detects the exact invalid incremental-response error in an SSE payload.
///
/// The ordinary body classifier intentionally parses JSON bodies only. Responses failures can
/// also arrive as `data:` SSE events, where treating this as the older generic
/// `previous_response_not_found` signal would incorrectly re-enter profile rotation.
pub fn runtime_sse_body_is_invalid_previous_response_id(body: &[u8]) -> bool {
    let mut stream = RuntimeSseEventStream::default();
    let mut invalid = false;
    let mut observe = |event: RuntimeParsedSseEvent| invalid |= event.invalid_previous_response_id;
    stream.consume_chunk(body, &mut observe);
    stream.finish_pending(observe);
    invalid
}

#[cfg(test)]
mod planner_tests {
    use super::*;

    #[test]
    fn sse_line_planner_handles_sse_field_shapes() {
        type Case = (&'static [u8], RuntimeSseLineKind, usize, usize);
        let cases: &[Case] = &[
            (b"\n", RuntimeSseLineKind::Blank, 0, 0),
            (b"\r\n", RuntimeSseLineKind::Blank, 0, 0),
            (b": ping\n", RuntimeSseLineKind::Ignore, 6, 6),
            (b"data\n", RuntimeSseLineKind::Data, 4, 4),
            (b"data:\n", RuntimeSseLineKind::Data, 5, 5),
            (b"data: hello\r\n", RuntimeSseLineKind::Data, 6, 11),
            (b"data:  hello\n", RuntimeSseLineKind::Data, 6, 12),
            (b"event: message\n", RuntimeSseLineKind::Ignore, 14, 14),
            (b"database: nope\n", RuntimeSseLineKind::Ignore, 14, 14),
            (b"data:\xff\n", RuntimeSseLineKind::Data, 5, 6),
        ];
        for (line, kind, value_start, value_end) in cases {
            assert_eq!(
                runtime_sse_line_plan(line),
                RuntimeSseLinePlan {
                    kind: *kind,
                    value_start: *value_start,
                    value_end: *value_end,
                },
                "line={line:?}"
            );
        }
        assert_eq!(
            runtime_sse_event_byte_plan(7, 4, 12),
            RuntimeSseEventBytePlan {
                next_bytes: 12,
                exceeds_limit: false,
            }
        );
        assert!(runtime_sse_event_byte_plan(8, 4, 12).exceeds_limit);
    }

    #[test]
    fn sse_stream_bounds_an_unterminated_line_and_resumes_response_id_capture() {
        let oversized_line = format!("data: {}", "x".repeat(RUNTIME_SSE_OBSERVATION_MAX_BYTES));
        let mut stream = RuntimeSseEventStream::default();
        stream.consume_chunk(oversized_line.as_bytes(), |_| {});

        assert!(stream.line.len() <= RUNTIME_SSE_OBSERVATION_MAX_BYTES + 1);

        let mut quota_blocked = false;
        let mut response_ids = Vec::new();
        stream.consume_chunk(
            b"\n\ndata: {\"error\":{\"code\":\"insufficient_quota\"}}\n\ndata: {\"type\":\"response.created\",\"response_id\":\"resp-after-line-limit\"}\n\n",
            |event| {
                quota_blocked |= event.quota_blocked;
                response_ids.extend(event.response_ids);
            },
        );
        assert!(quota_blocked);
        assert_eq!(response_ids, ["resp-after-line-limit"]);
    }

    #[test]
    fn sse_stream_discards_an_oversized_event_and_resumes_response_id_capture() {
        let data = "x".repeat(RUNTIME_SSE_OBSERVATION_MAX_BYTES / 2 + 1);
        let mut stream = RuntimeSseEventStream::default();
        stream.consume_chunk(
            b"data: {\"type\":\"response.created\",\"response_id\":\"resp-oversized\"}\n",
            |_| {},
        );
        stream.consume_chunk(format!("data: {data}\n").as_bytes(), |_| {});
        stream.consume_chunk(format!("data: {data}\n").as_bytes(), |_| {});

        let retained_data_bytes = stream.data_lines.iter().map(String::len).sum::<usize>();
        assert!(retained_data_bytes <= RUNTIME_SSE_OBSERVATION_MAX_BYTES);
        assert_eq!(stream.data_lines, [SSE_INVALID_DATA_MARKER]);

        let mut response_ids = Vec::new();
        stream.consume_chunk(
            b"\n\ndata: {\"type\":\"response.created\",\"response_id\":\"resp-after-event-limit\"}\n\n",
            |event| response_ids.extend(event.response_ids),
        );
        assert_eq!(response_ids, ["resp-after-event-limit"]);
    }

    #[test]
    fn sse_inspection_step_orders_precommit_terminal_signals() {
        let mut event = RuntimeParsedSseEvent {
            quota_blocked: true,
            rate_limited: true,
            overloaded: true,
            previous_response_not_found: true,
            ..RuntimeParsedSseEvent::default()
        };
        assert_eq!(
            runtime_sse_inspection_step(false, &event, true),
            (Some(RuntimeSseInspectionProgress::QuotaBlocked), false)
        );
        event.quota_blocked = false;
        assert_eq!(
            runtime_sse_inspection_step(false, &event, true),
            (
                Some(RuntimeSseInspectionProgress::RateLimited { retry_after: None }),
                false
            )
        );
        event.rate_limited = false;
        assert_eq!(
            runtime_sse_inspection_step(false, &event, true),
            (Some(RuntimeSseInspectionProgress::Overloaded), false)
        );
        event.overloaded = false;
        assert_eq!(
            runtime_sse_inspection_step(false, &event, true),
            (
                Some(RuntimeSseInspectionProgress::PreviousResponseNotFound),
                false
            )
        );
        event.previous_response_not_found = false;
        assert_eq!(
            runtime_sse_inspection_step(false, &event, true),
            (None, false)
        );
        assert_eq!(
            runtime_sse_inspection_step(false, &event, false),
            (None, true)
        );
        event.quota_blocked = true;
        assert_eq!(
            runtime_sse_inspection_step(true, &event, true),
            (None, true)
        );
    }
}
