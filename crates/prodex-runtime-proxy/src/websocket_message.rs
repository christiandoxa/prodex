use crate::{
    RuntimeHttpErrorAction, RuntimeHttpErrorClass, RuntimeHttpErrorPhase, RuntimeTokenUsage,
    RuntimeWebsocketErrorPayload, extract_runtime_proxy_previous_response_message,
    extract_runtime_proxy_previous_response_message_from_value,
    extract_runtime_response_ids_from_value, extract_runtime_token_usage_from_value,
    extract_runtime_turn_state_from_value, runtime_proxy_stale_continuation_message,
    runtime_response_event_type_from_value,
};
use prodex_mojo_core::MojoError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeBufferedWebsocketTextFrame {
    pub text: String,
    pub response_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeWebsocketRetryInspectionKind {
    ConnectionLimitReached,
    QuotaBlocked,
    RateLimited,
    Overloaded,
    PreviousResponseNotFound,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeInspectedWebsocketTextFrame {
    pub event_type: Option<String>,
    pub turn_state: Option<String>,
    pub response_ids: Vec<String>,
    pub token_usage: Option<RuntimeTokenUsage>,
    pub retry_kind: Option<RuntimeWebsocketRetryInspectionKind>,
    pub precommit_hold: bool,
    pub terminal_event: bool,
    pub retry_after: Option<std::time::Duration>,
}

pub fn runtime_websocket_should_promote_committed_profile(
    previous_response_id: Option<&str>,
    bound_profile: Option<&str>,
    request_turn_state: Option<&str>,
    turn_state_profile: Option<&str>,
    compact_followup_profile: Option<&(String, &'static str)>,
    _request_session_id_header_present: bool,
    bound_session_profile: Option<&str>,
) -> bool {
    prodex_mojo_core::runtime::websocket_response_plan(
        prodex_mojo_core::runtime::WebsocketResponsePlanInput {
            request_previous_response_present: previous_response_id.is_some(),
            request_turn_state_present: request_turn_state.is_some(),
            bound_profile_present: bound_profile.is_some(),
            turn_state_profile_present: turn_state_profile.is_some(),
            compact_followup_profile_present: compact_followup_profile.is_some(),
            bound_session_profile_present: bound_session_profile.is_some(),
            ..Default::default()
        },
    )
    .expect("Mojo websocket commit planning returned an invalid result")
    .committed_profile_promotion_allowed
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeWebsocketMessageLoopAction {
    Continue,
    Finished,
}

#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeWebsocketDirectCurrentFallbackReason {
    PrecommitBudgetExhausted,
    CandidateExhausted,
}

impl RuntimeWebsocketDirectCurrentFallbackReason {
    pub fn as_str(self) -> &'static str {
        prodex_mojo_core::observability::runtime_websocket_direct_fallback_reason_label(self as i64)
            .expect("Mojo websocket direct-fallback reason label returned invalid output")
    }

    pub fn reset_previous_response_retry_index_on_local_block(self) -> bool {
        prodex_mojo_core::runtime::websocket_response_plan(
            prodex_mojo_core::runtime::WebsocketResponsePlanInput {
                direct_fallback_reason: self as i64,
                ..Default::default()
            },
        )
        .expect("Mojo websocket fallback planning returned an invalid result")
        .reset_retry_index_on_local_block
    }
}

pub fn runtime_websocket_error_payload_from_http_body(body: &[u8]) -> RuntimeWebsocketErrorPayload {
    if body.is_empty() {
        return RuntimeWebsocketErrorPayload::Empty;
    }

    match std::str::from_utf8(body) {
        Ok(text) => RuntimeWebsocketErrorPayload::Text(text.to_string()),
        Err(_) => RuntimeWebsocketErrorPayload::Binary(body.to_vec()),
    }
}

pub fn runtime_proxy_websocket_error_payload_text(
    status: u16,
    code: &str,
    message: &str,
) -> String {
    serde_json::json!({
        "type": "error",
        "status": status,
        "error": {
            "code": code,
            "message": message,
        }
    })
    .to_string()
}

pub fn runtime_translate_previous_response_websocket_text_frame(payload: &str) -> String {
    payload.to_string()
}

pub fn runtime_translate_invalid_previous_response_websocket_error(
    payload: RuntimeWebsocketErrorPayload,
) -> RuntimeWebsocketErrorPayload {
    let RuntimeWebsocketErrorPayload::Text(text) = payload else {
        return payload;
    };
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return RuntimeWebsocketErrorPayload::Text(text);
    };
    if !crate::runtime_proxy_value_is_invalid_previous_response_id(&value) {
        return RuntimeWebsocketErrorPayload::Text(text);
    }
    let Some(error) = value
        .get_mut("error")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return RuntimeWebsocketErrorPayload::Text(text);
    };
    let serde_json::map::Entry::Vacant(entry) = error.entry("code") else {
        return RuntimeWebsocketErrorPayload::Text(text);
    };
    entry.insert(serde_json::Value::String(
        "previous_response_not_found".to_string(),
    ));
    RuntimeWebsocketErrorPayload::Text(value.to_string())
}

pub fn runtime_translate_precommit_previous_response_websocket_text_frame(payload: &str) -> String {
    let previous_response_message_present =
        extract_runtime_proxy_previous_response_message(payload.as_bytes()).is_some();
    let failed_response = serde_json::from_str::<serde_json::Value>(payload)
        .ok()
        .filter(|value| {
            runtime_response_event_type_from_value(value).as_deref() == Some("response.failed")
        });
    if !previous_response_message_present {
        return payload.to_string();
    }
    let message = runtime_proxy_stale_continuation_message();
    let Some(value) = failed_response else {
        return runtime_proxy_websocket_error_payload_text(409, "stale_continuation", message);
    };
    let error = serde_json::json!({
        "code": "stale_continuation",
        "message": message,
    });
    if value.get("response").is_some() {
        serde_json::json!({
            "type": "response.failed",
            "status": 409,
            "response": {
                "error": error,
            }
        })
        .to_string()
    } else {
        serde_json::json!({
            "type": "response.failed",
            "status": 409,
            "error": error,
        })
        .to_string()
    }
}

#[cfg(test)]
pub(crate) fn inspect_runtime_websocket_text_frame(
    payload: &str,
) -> RuntimeInspectedWebsocketTextFrame {
    inspect_runtime_websocket_text_frame_with_phase(payload, RuntimeHttpErrorPhase::PreCommit)
}

pub fn inspect_runtime_websocket_text_frame_with_phase(
    payload: &str,
    phase: RuntimeHttpErrorPhase,
) -> RuntimeInspectedWebsocketTextFrame {
    inspect_runtime_websocket_text_frame_with_phase_checked(payload, phase)
        .expect("websocket frame inspection returned invalid output")
}

/// Inspects and validates failure metadata in a WebSocket text frame.
pub fn inspect_runtime_websocket_text_frame_with_phase_checked(
    payload: &str,
    phase: RuntimeHttpErrorPhase,
) -> Result<RuntimeInspectedWebsocketTextFrame, MojoError> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(payload) else {
        return Ok(RuntimeInspectedWebsocketTextFrame::default());
    };

    let event_type = runtime_response_event_type_from_value(&value);
    let error_policy =
        crate::error_policy::runtime_stream_error_policy_from_value_checked(&value, phase)?;
    let terminal_frame_plan = runtime_websocket_terminal_frame_plan(&value, event_type.as_deref())?;
    let retry_kind = websocket_frame_retry_kind(
        error_policy.class,
        error_policy.action,
        terminal_frame_plan.connection_limit,
        extract_runtime_proxy_previous_response_message_from_value(&value).is_some(),
        phase,
    );
    let precommit_hold = event_type
        .as_deref()
        .is_some_and(runtime_proxy_precommit_hold_event_kind);
    let terminal_event = event_type
        .as_deref()
        .is_some_and(runtime_responses_websocket_terminal_event_kind)
        || terminal_frame_plan.terminal;

    Ok(RuntimeInspectedWebsocketTextFrame {
        event_type,
        turn_state: extract_runtime_turn_state_from_value(&value),
        response_ids: extract_runtime_response_ids_from_value(&value),
        token_usage: extract_runtime_token_usage_from_value(&value),
        retry_kind,
        precommit_hold,
        terminal_event,
        retry_after: error_policy.retry_after,
    })
}

fn websocket_frame_retry_kind(
    class: RuntimeHttpErrorClass,
    action: RuntimeHttpErrorAction,
    connection_limit: bool,
    previous_response_not_found: bool,
    phase: RuntimeHttpErrorPhase,
) -> Option<RuntimeWebsocketRetryInspectionKind> {
    use RuntimeHttpErrorAction as Action;
    use RuntimeHttpErrorClass as Class;
    use RuntimeWebsocketRetryInspectionKind as Retry;

    if connection_limit {
        return Some(Retry::ConnectionLimitReached);
    }
    if previous_response_not_found {
        return Some(Retry::PreviousResponseNotFound);
    }
    if phase == RuntimeHttpErrorPhase::Committed {
        return None;
    }
    match (action, class) {
        (Action::RetryProfile, Class::RateLimited) => Some(Retry::RateLimited),
        (Action::RetryProfile, Class::Overload | Class::TransientServer)
        | (Action::RotateProfile, Class::ProfileUnavailable) => Some(Retry::Overloaded),
        (Action::RotateProfile, Class::Quota) => Some(Retry::QuotaBlocked),
        (Action::PassThrough, _)
        | (
            Action::RotateProfile,
            Class::RateLimited | Class::Overload | Class::TransientServer | Class::Other,
        )
        | (Action::RetryProfile, Class::Quota | Class::ProfileUnavailable | Class::Other) => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WebsocketTerminalFramePlan {
    connection_limit: bool,
    terminal: bool,
}

fn runtime_websocket_terminal_frame_plan(
    value: &serde_json::Value,
    event_type: Option<&str>,
) -> Result<WebsocketTerminalFramePlan, MojoError> {
    const MAX_TERMINAL_TEXT_BYTES: usize = 262_144;
    let nested_code = value
        .get("error")
        .and_then(|error| error.get("code"))
        .and_then(serde_json::Value::as_str);
    let top_code = value.get("code").and_then(serde_json::Value::as_str);
    if [event_type, nested_code, top_code]
        .into_iter()
        .flatten()
        .any(|text| text.len() > MAX_TERMINAL_TEXT_BYTES)
    {
        return Err(MojoError::InvalidInput);
    }
    let connection_limit = [nested_code, top_code]
        .into_iter()
        .flatten()
        .any(|code| code.eq_ignore_ascii_case("websocket_connection_limit_reached"));
    // An explicit status field owns precedence, including null or invalid values.
    let status = value
        .get("status")
        .or_else(|| value.get("status_code"))
        .and_then(serde_json::Value::as_u64)
        .and_then(|status| u16::try_from(status).ok());
    Ok(WebsocketTerminalFramePlan {
        connection_limit,
        terminal: event_type == Some("error")
            && (connection_limit || status.is_some_and(|status| status >= 400)),
    })
}

/// Events that can arrive before model output commits the response.
pub fn runtime_proxy_precommit_hold_event_kind(kind: &str) -> bool {
    matches!(
        kind,
        "keepalive"
            | "codex.rate_limits"
            | "codex.response.metadata"
            | "response.metadata"
            | "response.created"
            | "response.in_progress"
            | "response.queued"
            | "response.output_item.added"
            | "response.content_part.added"
            | "response.reasoning_summary_part.added"
    )
}

pub fn runtime_realtime_websocket_terminal_event_kind(kind: &str) -> bool {
    matches!(
        kind,
        "session.started"
            | "session.updated"
            | "conversation.item.added"
            | "conversation.item.done"
            | "delegation.created"
            | "response.cancelled"
            | "response.done"
            | "turn.done"
            | "error"
    )
}

pub(crate) fn runtime_responses_websocket_terminal_event_kind(kind: &str) -> bool {
    matches!(
        kind,
        "response.completed" | "response.failed" | "response.incomplete"
    )
}

#[cfg(test)]
pub(crate) fn is_runtime_terminal_event(payload: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(payload) else {
        return false;
    };
    let event_type = runtime_response_event_type_from_value(&value);
    event_type
        .as_deref()
        .is_some_and(runtime_responses_websocket_terminal_event_kind)
        || runtime_websocket_terminal_frame_plan(&value, event_type.as_deref())
            .expect("websocket terminal-frame input exceeds text limits")
            .terminal
}

#[cfg(test)]
#[path = "../tests/src/websocket_message.rs"]
mod tests;
