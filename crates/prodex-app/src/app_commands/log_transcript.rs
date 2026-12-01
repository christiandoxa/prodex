use super::log_transcript_text::{
    normalize_transcript_safe_text, transcript_visible_message_text, transcript_visible_tool_output,
};
use super::*;
use crate::app_commands::log_format::local_log_timestamp;
use prodex_mojo_core::json::SessionPromptWriteJsonCheck;
use prodex_runtime_doctor::read_runtime_log_tail;
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct TranscriptEvent {
    pub(crate) timestamp: String,
    pub(crate) source: String,
    pub(crate) text: String,
}

#[cfg(test)]
pub(crate) fn read_new_transcript_events(path: &Path, state: &mut FollowedLog) -> Result<()> {
    for event in collect_new_transcript_events(path, state)? {
        print_transcript_event(&event)?;
    }
    Ok(())
}

pub(crate) fn collect_new_transcript_events(
    path: &Path,
    state: &mut FollowedLog,
) -> Result<Vec<TranscriptEvent>> {
    let mut events = Vec::new();
    for line in collect_new_followed_lines(path, state)? {
        for event in transcript_events_from_session_line(&line) {
            if events.last().is_some_and(|last: &TranscriptEvent| {
                last.timestamp == event.timestamp
                    && last.source == event.source
                    && last.text == event.text
            }) {
                continue;
            }
            events.push(event);
        }
    }
    Ok(events)
}

pub(crate) fn latest_transcript_event() -> Result<Option<TranscriptEvent>> {
    for path in recent_session_log_paths()? {
        let tail = match read_runtime_log_tail(&path, SESSION_SNAPSHOT_TAIL_BYTES) {
            Ok(tail) => tail,
            Err(_) => continue,
        };
        let mut latest = None;
        for line in String::from_utf8_lossy(&tail).lines() {
            for event in transcript_events_from_session_line(line) {
                if crate::app_commands::log_format::log_latest_timestamp_wins(
                    latest
                        .as_ref()
                        .map(|current: &TranscriptEvent| current.timestamp.as_str()),
                    &event.timestamp,
                ) {
                    latest = Some(event);
                }
            }
        }
        if latest.is_some() {
            return Ok(latest);
        }
    }
    Ok(None)
}

pub(crate) fn transcript_events_from_session_line(line: &str) -> Vec<TranscriptEvent> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
        return Vec::new();
    };
    let timestamp = value
        .get("timestamp")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("-")
        .to_string();
    let timestamp = local_log_timestamp(&timestamp);
    let Some(record_type) = value.get("type").and_then(serde_json::Value::as_str) else {
        return Vec::new();
    };
    let Some(payload) = value.get("payload") else {
        return Vec::new();
    };

    let events = match record_type {
        "event_msg" => event_msg_transcript_event(timestamp, payload)
            .into_iter()
            .collect(),
        "session_meta" => session_context_transcript_events(timestamp, payload),
        "turn_context" => context_fields_transcript_event(
            timestamp,
            "turn-context",
            &[
                ("model", payload.get("model")),
                ("effort", payload.get("effort")),
                ("summary", payload.get("summary")),
                ("approval", payload.get("approval_policy")),
                ("cwd", payload.get("cwd")),
            ],
        )
        .into_iter()
        .collect(),
        "response_item" => response_item_transcript_event(timestamp, payload)
            .into_iter()
            .collect(),
        _ => Vec::new(),
    };
    events
        .into_iter()
        .map(|mut event| {
            event.text = transcript_safe_text(&event.text);
            event
        })
        .filter(|event| !event.text.trim().is_empty())
        .collect()
}

fn transcript_safe_text(text: &str) -> String {
    let redacted = redaction::redaction_redact_secret_like_text(text);
    normalize_transcript_safe_text(&redacted)
}

fn session_context_transcript_events(timestamp: String, payload: &Value) -> Vec<TranscriptEvent> {
    let mut events = Vec::new();
    if let Some(text) = payload
        .get("base_instructions")
        .and_then(|instructions| instructions.get("text"))
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
    {
        events.push(TranscriptEvent {
            timestamp: timestamp.clone(),
            source: "prompt-engineering".to_string(),
            text: text.to_string(),
        });
    }

    // A present primary provider takes precedence even when it is not a string.
    let provider = payload
        .get("model_provider")
        .or_else(|| payload.get("provider"));
    events.extend(context_fields_transcript_event(
        timestamp,
        "session-context",
        &[
            ("provider", provider),
            ("source", payload.get("source")),
            ("originator", payload.get("originator")),
            ("cwd", payload.get("cwd")),
        ],
    ));
    events
}

fn context_fields_transcript_event(
    timestamp: String,
    source: &str,
    fields: &[(&str, Option<&Value>)],
) -> Option<TranscriptEvent> {
    let mut text = String::new();
    for (label, value) in fields {
        if let Some(value) = value.and_then(Value::as_str) {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(label);
            text.push('=');
            text.push_str(value);
        }
    }
    (!text.is_empty()).then(|| TranscriptEvent {
        timestamp,
        source: source.to_string(),
        text,
    })
}

fn reasoning_transcript_event(timestamp: String, payload: &Value) -> Option<TranscriptEvent> {
    let summary = payload.get("summary")?;
    let parts = summary
        .as_array()
        .map_or_else(|| std::slice::from_ref(summary), Vec::as_slice);
    let mut text = String::new();
    for part in parts {
        let Some(part) = part
            .get("text")
            .or_else(|| part.get("summary_text"))
            .unwrap_or(part)
            .as_str()
            .filter(|part| !part.trim().is_empty())
        else {
            continue;
        };
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(part);
    }
    (!text.is_empty()).then(|| TranscriptEvent {
        timestamp,
        source: "reasoning".to_string(),
        text,
    })
}

fn event_msg_transcript_event(timestamp: String, payload: &Value) -> Option<TranscriptEvent> {
    let event_type = payload.get("type").and_then(Value::as_str)?;
    let protocol_source = transcript_protocol_source(event_type).or_else(|| {
        event_type
            .contains("tool_call")
            .then_some(TranscriptProtocolSource::Tool)
    });
    if let Some(protocol_source) = protocol_source {
        return Some(protocol_transcript_event(
            timestamp,
            payload,
            event_type,
            protocol_source,
        ));
    }
    if transcript_is_status_event(event_type) {
        let status = payload.get("status").and_then(Value::as_str);
        let is_error = event_type == "error"
            || event_type.contains("fail")
            || event_type.contains("abort")
            || status.is_some_and(|status| status.contains("fail") || status.contains("error"));
        let source = if is_error { "error" } else { "terminal" };
        return Some(status_transcript_event(
            timestamp, payload, event_type, source,
        ));
    }
    let (source, field) = match event_type {
        "user_message" => ("user", "message"),
        "agent_message" => ("assistant", "message"),
        "agent_reasoning" => ("reasoning", "text"),
        _ => return None,
    };
    Some(TranscriptEvent {
        timestamp,
        source: source.to_string(),
        text: payload
            .get(field)
            .and_then(Value::as_str)
            .and_then(transcript_visible_message_text)
            .unwrap_or_default(),
    })
}

fn response_item_transcript_event(timestamp: String, payload: &Value) -> Option<TranscriptEvent> {
    let item_type = payload.get("type").and_then(Value::as_str)?;
    let event = match item_type {
        "message" => response_message_transcript_event(timestamp, payload)?,
        "function_call" => tool_call_transcript_event(
            timestamp,
            payload,
            "tool",
            payload
                .get("arguments")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        "function_call_output" | "custom_tool_call_output" => {
            tool_output_transcript_event(timestamp, payload.get("output").and_then(Value::as_str))
        }
        "custom_tool_call" => tool_call_transcript_event(
            timestamp,
            payload,
            "custom-tool",
            payload
                .get("input")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        "local_shell_call" | "shell_call" => {
            let text = ["command", "arguments", "action"]
                .into_iter()
                .find_map(|field| payload.get(field))
                .and_then(transcript_json_text)
                .unwrap_or_default();
            tool_call_transcript_event(timestamp, payload, "shell", text)
        }
        "local_shell_call_output" | "shell_call_output" => {
            let text = ["output", "aggregated_output", "stdout"]
                .into_iter()
                .find_map(|field| payload.get(field))
                .and_then(transcript_json_text);
            tool_output_transcript_event(timestamp, text.as_deref())
        }
        "reasoning" => reasoning_transcript_event(timestamp, payload)?,
        _ => {
            let source = transcript_protocol_source(item_type).or_else(|| {
                matches!(
                    item_type,
                    "computer_call"
                        | "computer_call_output"
                        | "web_search_call"
                        | "file_search_call"
                        | "code_interpreter_call"
                )
                .then_some(TranscriptProtocolSource::Tool)
            })?;
            protocol_transcript_event(timestamp, payload, item_type, source)
        }
    };
    (!event.text.trim().is_empty()).then_some(event)
}

fn response_message_transcript_event(
    timestamp: String,
    payload: &Value,
) -> Option<TranscriptEvent> {
    let role = payload
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or("message");
    if role == "user" && !transcript_user_message_is_visible(payload) {
        return None;
    }
    let text = payload
        .get("content")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| {
                    // A present text value takes precedence over the content alias.
                    part.get("text")
                        .or_else(|| part.get("content"))
                        .and_then(Value::as_str)
                        .and_then(transcript_visible_message_text)
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    Some(TranscriptEvent {
        timestamp,
        source: role.to_string(),
        text,
    })
}

fn transcript_user_message_is_visible(payload: &Value) -> bool {
    let tree = crate::json_boundary::app_json_tree_without_wire(payload)
        .expect("transcript payload exceeded the prompt visibility boundary");
    prodex_mojo_core::json::session_prompt_write_json_check(
        &tree.nodes,
        SessionPromptWriteJsonCheck::TranscriptPayloadVisible,
    )
    .expect("transcript prompt visibility check failed")
}

enum TranscriptProtocolSource {
    Tool,
    Mcp,
    Agent,
}

fn transcript_protocol_source(kind: &str) -> Option<TranscriptProtocolSource> {
    if kind.contains("mcp") {
        Some(TranscriptProtocolSource::Mcp)
    } else if kind.contains("subagent") || kind.contains("sub_agent") {
        Some(TranscriptProtocolSource::Agent)
    } else {
        None
    }
}

fn transcript_is_status_event(kind: &str) -> bool {
    matches!(
        kind,
        "task_started"
            | "task_complete"
            | "task_completed"
            | "turn_started"
            | "turn_complete"
            | "turn_completed"
            | "turn_aborted"
            | "turn_cancelled"
            | "turn_interrupted"
            | "turn_failed"
            | "command_execution_started"
            | "command_execution_completed"
            | "command_execution_finished"
            | "command_execution_output"
            | "exec_command_begin"
            | "exec_command_end"
            | "error"
    ) || (kind.contains("command") && kind.contains("status"))
}

fn protocol_transcript_event(
    timestamp: String,
    payload: &Value,
    event_type: &str,
    family: TranscriptProtocolSource,
) -> TranscriptEvent {
    let mut fields = Vec::new();
    let mut has_status = false;
    let aliases: [(&str, &[&str]); 5] = [
        ("server", &["server", "server_label", "server_name"]),
        ("tool", &["tool", "tool_name"]),
        ("name", &["name"]),
        ("status", &["status"]),
        ("phase", &["phase"]),
    ];
    for (label, keys) in aliases {
        if let Some(value) = keys.iter().find_map(|key| {
            payload
                .get(*key)
                .and_then(Value::as_str)
                .and_then(transcript_safe_operation_value)
                .filter(|value| !value.is_empty())
        }) {
            fields.push(format!("{label}={value}"));
            has_status |= label == "status";
        }
    }
    if !has_status
        && let Some(status) = event_type
            .strip_prefix("subagent_")
            .or_else(|| event_type.strip_prefix("sub_agent_"))
    {
        fields.push(format!("status={status}"));
    }
    let source = match family {
        TranscriptProtocolSource::Tool => "tool",
        TranscriptProtocolSource::Mcp => "mcp",
        TranscriptProtocolSource::Agent => "agent",
    };
    TranscriptEvent {
        timestamp,
        source: source.to_string(),
        text: transcript_operation_fields(event_type, &fields),
    }
}

fn status_transcript_event(
    timestamp: String,
    payload: &Value,
    event_type: &str,
    source: &str,
) -> TranscriptEvent {
    let mut fields = Vec::new();
    for key in [
        "status",
        "exit_code",
        "exit_status",
        "reason",
        "duration_ms",
        "message",
    ] {
        if let Some(value) = payload
            .get(key)
            .and_then(transcript_json_scalar)
            .filter(|value| !value.is_empty())
        {
            fields.push(format!("{key}={value}"));
        }
    }
    for key in ["stdout", "stderr", "output"] {
        if let Some(value) = payload
            .get(key)
            .and_then(transcript_json_text)
            .map(|value| transcript_safe_text(&value))
            .filter(|value| !value.is_empty())
        {
            fields.push(format!("{key}:\n{value}"));
        }
    }
    TranscriptEvent {
        timestamp,
        source: source.to_string(),
        text: transcript_operation_fields(event_type, &fields),
    }
}

fn transcript_operation_fields(event_type: &str, fields: &[String]) -> String {
    if fields.is_empty() {
        event_type.replace('_', " ")
    } else {
        fields.join(" ")
    }
}

fn transcript_json_scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => transcript_safe_operation_value(value),
        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

fn transcript_json_text(value: &Value) -> Option<String> {
    match value {
        Value::Array(_) | Value::Object(_) => Some(value.to_string()),
        _ => transcript_json_scalar(value),
    }
}

fn tool_call_transcript_event(
    timestamp: String,
    payload: &Value,
    fallback: &str,
    text: String,
) -> TranscriptEvent {
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .map(transcript_tool_name)
        .unwrap_or_else(|| fallback.to_string());
    TranscriptEvent {
        timestamp,
        source: format!("tool-call:{name}"),
        text,
    }
}

fn tool_output_transcript_event(timestamp: String, text: Option<&str>) -> TranscriptEvent {
    TranscriptEvent {
        timestamp,
        source: "tool-output".to_string(),
        text: text
            .and_then(transcript_visible_tool_output)
            .unwrap_or_default(),
    }
}

fn transcript_tool_name(value: &str) -> String {
    let value = redaction::redaction_redact_secret_like_text(value);
    if value.is_empty() {
        return "tool".to_string();
    }
    value
        .chars()
        .take(96)
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.' | ':') {
                character
            } else {
                '_'
            }
        })
        .collect()
}

fn transcript_safe_operation_value(value: &str) -> Option<String> {
    const MAX_CHARS: usize = 192;
    let value = redaction::redaction_redact_secret_like_text(value);
    let mut end = value.len();
    let mut has_text = false;
    for (index, (offset, character)) in value.char_indices().enumerate() {
        // Reject controls anywhere in the value, including beyond the visible prefix.
        if character.is_control() {
            return None;
        }
        has_text |= !character.is_whitespace();
        if index == MAX_CHARS {
            end = offset;
        }
    }
    if !has_text {
        return None;
    }
    let mut result = value[..end].to_string();
    if end < value.len() {
        result.push('…');
    }
    Some(result)
}

#[cfg(test)]
#[path = "log_transcript_visibility_tests.rs"]
mod visibility_tests;
