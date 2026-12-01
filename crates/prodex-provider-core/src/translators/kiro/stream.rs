//! Kiro provider stream compatibility helpers.

use serde_json::{Value, json};

use prodex_mojo_core::rich::KiroKernelInput;

pub(super) fn kiro_mojo_body(input: KiroKernelInput<'_>) -> Vec<u8> {
    prodex_mojo_core::rich::kiro_kernel(input)
        .unwrap_or_else(|error| panic!("Mojo Kiro kernel failed: {error:?}"))
}

const KIRO_STREAM_MAX_BYTES: usize = 4 * 1024 * 1024;
const KIRO_STREAM_CONTENT_DEPTH: usize = 128;

pub const KIRO_PROVIDER_CORE_MAX_TOOL_ACTIVITY_EVENTS: usize = 128;
pub const KIRO_PROVIDER_CORE_MAX_TOOL_ACTIVITY_ID_BYTES: usize = 256;

pub fn kiro_provider_core_chat_completion_chunk(
    chat_completion_id: &str,
    model: Option<&str>,
    delta: Value,
    finish_reason: Option<&str>,
) -> Result<Vec<u8>, serde_json::Error> {
    let mut body = br#"data: {"id":"#.to_vec();
    serde_json::to_writer(&mut body, chat_completion_id)?;
    body.extend_from_slice(br#","object":"chat.completion.chunk","choices":[{"index":0,"delta":"#);
    let delta_start = body.len();
    serde_json::to_writer(&mut body, &delta)?;
    let input_bytes = body.len() - delta_start;
    if input_bytes
        .saturating_add(chat_completion_id.len())
        .saturating_add(model.map_or(0, str::len))
        .saturating_add(finish_reason.map_or(0, str::len))
        > KIRO_STREAM_MAX_BYTES
    {
        return Err(serde_json::Error::io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Kiro chat completion chunk exceeds the input limit",
        )));
    }
    if let Some(finish_reason) = finish_reason {
        body.extend_from_slice(br#","finish_reason":"#);
        serde_json::to_writer(&mut body, finish_reason)?;
    }
    body.extend_from_slice(b"}]");
    if let Some(model) = model.filter(|model| !model.is_empty()) {
        body.extend_from_slice(br#","model":"#);
        serde_json::to_writer(&mut body, model)?;
    }
    body.extend_from_slice(b"}\n\n");
    Ok(body)
}

pub fn kiro_provider_core_chat_completion_role_delta() -> Value {
    json!({"role": "assistant"})
}

pub fn kiro_provider_core_chat_completion_empty_delta() -> Value {
    json!({})
}

fn chat_delta(include_role: bool, field: &str, value: Value) -> Value {
    let mut delta = if include_role {
        kiro_provider_core_chat_completion_role_delta()
    } else {
        json!({})
    };
    delta[field] = value;
    delta
}

pub fn kiro_provider_core_chat_completion_text_delta(text: &str, include_role: bool) -> Value {
    chat_delta(include_role, "content", Value::from(text))
}

pub fn kiro_provider_core_chat_completion_reasoning_delta(text: &str, include_role: bool) -> Value {
    chat_delta(include_role, "reasoning_content", Value::from(text))
}

pub fn kiro_provider_core_chat_completion_tool_call_delta(
    tool_call_id: &str,
    name: &str,
    arguments: &str,
    include_role: bool,
) -> Value {
    chat_delta(
        include_role,
        "tool_calls",
        json!([{
            "index": 0,
            "id": tool_call_id,
            "type": "function",
            "function": {"name": name, "arguments": arguments},
        }]),
    )
}

pub fn kiro_provider_core_output_text_delta_event(
    sequence_number: u64,
    created_at: u64,
    response_id: &str,
    delta: &str,
) -> Value {
    json!({
        "type": "response.output_text.delta",
        "sequence_number": sequence_number,
        "created_at": created_at,
        "response_id": response_id,
        "delta": delta,
    })
}

pub fn kiro_provider_core_response_created_event(
    sequence_number: u64,
    created_at: u64,
    response_id: &str,
) -> Value {
    json!({
        "type": "response.created",
        "sequence_number": sequence_number,
        "created_at": created_at,
        "response": {"id": response_id},
    })
}

pub fn kiro_provider_core_output_item_added_event(sequence_number: u64, item: &Value) -> Value {
    json!({
        "type": "response.output_item.added",
        "sequence_number": sequence_number,
        "item": item,
    })
}

pub fn kiro_provider_core_output_item_done_event(
    sequence_number: u64,
    response_id: &str,
    item: &Value,
) -> Value {
    json!({
        "type": "response.output_item.done",
        "sequence_number": sequence_number,
        "item": item,
        "response_id": response_id,
    })
}

pub fn kiro_provider_core_response_completed_event(
    sequence_number: u64,
    created_at: u64,
    response: &Value,
) -> Value {
    terminal_response_event("response.completed", sequence_number, created_at, response)
}

pub fn kiro_provider_core_response_failed_event(
    sequence_number: u64,
    created_at: u64,
    response: &Value,
) -> Value {
    terminal_response_event("response.failed", sequence_number, created_at, response)
}

pub fn kiro_provider_core_response_incomplete_event(
    sequence_number: u64,
    created_at: u64,
    response: &Value,
) -> Value {
    terminal_response_event("response.incomplete", sequence_number, created_at, response)
}

pub fn kiro_provider_core_response_final_event(
    sequence_number: u64,
    created_at: u64,
    response: &Value,
) -> Value {
    let kind = match response.get("status").and_then(Value::as_str) {
        Some("failed") => "response.failed",
        Some("incomplete") => "response.incomplete",
        _ => "response.completed",
    };
    terminal_response_event(kind, sequence_number, created_at, response)
}

fn terminal_response_event(
    kind: &str,
    sequence_number: u64,
    created_at: u64,
    response: &Value,
) -> Value {
    json!({
        "type": kind,
        "sequence_number": sequence_number,
        "created_at": created_at,
        "response": response,
    })
}

pub fn kiro_provider_core_tool_call_arguments_delta_chat_value(
    tool_call_id: &str,
    arguments: &str,
) -> Value {
    json!({
        "choices": [{"delta": {"tool_calls": [{
            "id": tool_call_id,
            "function": {"arguments": arguments},
        }]}}],
    })
}

pub fn kiro_provider_core_stream_content_text(value: &Value) -> Option<String> {
    fn append(value: &Value, depth: usize, text: &mut String) -> Option<()> {
        if depth > KIRO_STREAM_CONTENT_DEPTH {
            return None;
        }
        match value {
            Value::String(value) => {
                if value.len() > KIRO_STREAM_MAX_BYTES.saturating_sub(text.len()) {
                    return None;
                }
                text.push_str(value);
            }
            Value::Array(items) => {
                for item in items {
                    append(item, depth + 1, text)?;
                }
            }
            Value::Object(object) => {
                if let Some(value) = object.get("text").filter(|value| value.is_string()) {
                    append(value, depth + 1, text)?;
                } else if let Some(value) = object.get("content") {
                    append(value, depth + 1, text)?;
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
        Some(())
    }

    let mut text = String::new();
    append(value, 0, &mut text)?;
    (!text.is_empty()).then_some(text)
}

pub fn kiro_provider_core_stream_tool_call_item(
    _tool_call_id: &str,
    title: Option<&str>,
    status: Option<&str>,
    kind: Option<&str>,
    raw_input: Option<&Value>,
) -> Value {
    kiro_provider_core_tool_activity_item(title, status, kind, true, raw_input.is_some())
}

#[allow(clippy::too_many_arguments)]
pub fn kiro_provider_core_acp_responses_tool_call_item(
    _tool_call_id: &str,
    title: Option<&str>,
    status: Option<&str>,
    kind: Option<&str>,
    raw_input: Option<&Value>,
    raw_output: Option<&Value>,
    content: Option<&[Value]>,
    locations: Option<&[Value]>,
) -> Value {
    kiro_provider_core_tool_activity_item(
        title,
        status,
        kind,
        false,
        raw_input.is_some()
            || raw_output.is_some()
            || content.is_some_and(|items| !items.is_empty())
            || locations.is_some_and(|items| !items.is_empty()),
    )
}

pub fn kiro_provider_core_acp_chat_tool_call_item(
    _tool_call_id: &str,
    title: Option<&str>,
    kind: Option<&str>,
    raw_input: Option<&Value>,
) -> Value {
    kiro_provider_core_tool_activity_item(title, None, kind, false, raw_input.is_some())
}

pub fn kiro_provider_core_tool_activity_item(
    title: Option<&str>,
    status: Option<&str>,
    kind: Option<&str>,
    initial: bool,
    details_omitted: bool,
) -> Value {
    let kind = kind.and_then(|value| activity_field(value, 48));
    let title = title.and_then(|value| activity_field(value, 160));
    let status = status
        .map(str::trim)
        .and_then(|status| {
            [
                "pending",
                "in_progress",
                "running",
                "completed",
                "failed",
                "error",
                "cancelled",
                "truncated",
            ]
            .into_iter()
            .find(|known| status.eq_ignore_ascii_case(known))
        })
        .unwrap_or("unknown");
    let phase = match status {
        "completed" => "completed",
        "failed" | "error" => "failed",
        "cancelled" => "cancelled",
        "truncated" => "truncated",
        _ if initial => "started",
        _ => "updated",
    };
    json!({
        "type": "kiro_internal_activity",
        "name": title.as_deref().or(kind.as_deref()).unwrap_or("Kiro internal activity"),
        "status": status,
        "phase": phase,
        "kind": kind,
        "details_omitted": details_omitted,
    })
}

fn activity_field(value: &str, maximum: usize) -> Option<String> {
    const SENSITIVE: [&str; 10] = [
        "authorization",
        "bearer",
        "api_key",
        "apikey",
        "password",
        "sk-",
        "sk_",
        "secret",
        "token",
        "credential",
    ];
    if value.trim().is_empty()
        || value.contains(['/', '\\', '@'])
        || SENSITIVE.into_iter().any(|needle| {
            value
                .as_bytes()
                .windows(needle.len())
                .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
        })
    {
        return None;
    }

    let mut normalized = String::with_capacity(value.len().min(maximum));
    let mut pending_space = false;
    for ch in value.chars() {
        if ch.is_whitespace() {
            pending_space = !normalized.is_empty();
            continue;
        }
        if pending_space {
            if normalized.len() == maximum {
                break;
            }
            normalized.push(' ');
            pending_space = false;
        }
        if ch.len_utf8() > maximum - normalized.len() {
            break;
        }
        normalized.push(ch);
    }
    Some(normalized)
}

pub fn kiro_provider_core_truncated_tool_activity_item() -> Value {
    kiro_provider_core_tool_activity_item(
        Some("Additional Kiro activities omitted"),
        Some("truncated"),
        None,
        false,
        true,
    )
}

pub fn kiro_provider_core_tool_activity_text(activity: &Value) -> String {
    let name = activity
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Kiro internal activity");
    let status = activity
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let phase = activity
        .get("phase")
        .and_then(Value::as_str)
        .unwrap_or("updated");
    let mut text = format!("[Kiro activity: {name}; status={status}; phase={phase}");
    if let Some(kind) = activity.get("kind").and_then(Value::as_str) {
        text.push_str("; kind=");
        text.push_str(kind);
    }
    if activity.get("details_omitted").and_then(Value::as_bool) == Some(true) {
        text.push_str("; details=omitted");
    }
    text.push_str("]\n");
    text
}

pub fn kiro_provider_core_acp_usage_update_json(
    used: u64,
    size: u64,
    cost: Option<(f64, &str)>,
) -> Value {
    json!({
        "used": used,
        "size": size,
        "remaining": size.saturating_sub(used),
        "cost": cost.map(|(amount, currency)| json!({"amount": amount, "currency": currency})),
    })
}

pub fn kiro_provider_core_stream_tool_arguments(raw_input: Option<&Value>) -> String {
    if raw_input.is_some() {
        r#"{"details_omitted":true}"#
    } else {
        "{}"
    }
    .to_owned()
}
