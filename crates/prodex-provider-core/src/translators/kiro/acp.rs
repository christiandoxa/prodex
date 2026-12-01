//! Kiro ACP compatibility helpers.

use super::stream::{
    KIRO_PROVIDER_CORE_MAX_TOOL_ACTIVITY_EVENTS, kiro_provider_core_truncated_tool_activity_item,
};
use serde_json::{Map, Value, json};

pub fn kiro_provider_core_acp_initialize_request(
    id: u64,
    client_name: &str,
    client_title: &str,
    client_version: &str,
) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "initialize",
        "params": {
            "protocolVersion": 1,
            "clientCapabilities": {
                "fs": {"readTextFile": false, "writeTextFile": false},
                "terminal": false,
                "auth": {"terminal": false},
            },
            "clientInfo": {"name": client_name, "title": client_title, "version": client_version},
        },
    })
}

pub fn kiro_provider_core_acp_session_new_request(id: u64, cwd: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "session/new",
        "params": {"cwd": cwd, "mcpServers": []},
    })
}

pub fn kiro_provider_core_acp_session_prompt_request(
    id: u64,
    session_id: &str,
    prompt: &str,
) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "session/prompt",
        "params": {"sessionId": session_id, "prompt": [{"type": "text", "text": prompt}]},
    })
}

pub fn kiro_provider_core_acp_model_value(model_id: &str, name: &str) -> Value {
    json!({"id": model_id, "name": name, "object": "model", "owned_by": "kiro-cli"})
}

pub fn kiro_provider_core_acp_assistant_output_message(text: &str) -> Value {
    json!({
        "type": "message",
        "role": "assistant",
        "content": [{"type": "output_text", "text": text}],
    })
}

pub fn kiro_provider_core_acp_response_value(
    response_id: &str,
    created_at: u64,
    model: &str,
    output: Vec<Value>,
) -> Value {
    let mut response =
        json!({"id": response_id, "object": "response", "created_at": created_at, "model": model});
    response["output"] = Value::Array(output);
    response
}

pub fn kiro_provider_core_acp_chat_assistant_message(
    assistant_text: &str,
    reasoning_text: &str,
    tool_calls: Vec<Value>,
) -> Option<Value> {
    let has_tools = !tool_calls.is_empty();
    if assistant_text.is_empty() && reasoning_text.is_empty() && !has_tools {
        return None;
    }
    let content = (!assistant_text.is_empty() || has_tools).then_some(assistant_text);
    let mut assistant = json!({"role": "assistant", "content": content});
    if !reasoning_text.is_empty() {
        assistant["reasoning_content"] = Value::from(reasoning_text);
    }
    if has_tools {
        assistant["tool_calls"] = Value::Array(tool_calls);
    }
    Some(assistant)
}

pub fn kiro_provider_core_acp_plan_entry(content: &str, priority: &str, status: &str) -> Value {
    json!({"content": content, "priority": priority, "status": status})
}

pub fn kiro_provider_core_acp_error_value(code: i64, message: &str) -> Value {
    json!({"code": code.to_string(), "message": message})
}

pub fn kiro_provider_core_acp_mark_failed_response(response: &mut Value, code: i64, message: &str) {
    response["status"] = Value::String("failed".to_string());
    response["error"] = kiro_provider_core_acp_error_value(code, message);
}

pub fn kiro_provider_core_acp_session_info(title: Option<&str>, updated_at: Option<&str>) -> Value {
    json!({"title": title, "updated_at": updated_at})
}

#[allow(clippy::too_many_arguments)]
pub fn kiro_provider_core_acp_metadata(
    reasoning_text: &str,
    usage_update: Option<Value>,
    plan_entries: Option<Vec<Value>>,
    available_commands: Option<Vec<Value>>,
    current_mode_id: Option<&str>,
    session_title: Option<&str>,
    session_updated_at: Option<&str>,
    stop_reason: Option<&str>,
    mut tool_activities: Vec<Value>,
) -> Option<Value> {
    let session_info = (session_title.is_some() || session_updated_at.is_some())
        .then(|| kiro_provider_core_acp_session_info(session_title, session_updated_at));
    if tool_activities.len() > KIRO_PROVIDER_CORE_MAX_TOOL_ACTIVITY_EVENTS {
        tool_activities.truncate(KIRO_PROVIDER_CORE_MAX_TOOL_ACTIVITY_EVENTS - 1);
        tool_activities.push(kiro_provider_core_truncated_tool_activity_item());
    }
    let kiro: Map<String, Value> = [
        (
            "reasoning_content",
            (!reasoning_text.is_empty()).then(|| Value::from(reasoning_text)),
        ),
        ("usage_update", usage_update),
        ("plan", plan_entries.map(Value::Array)),
        ("available_commands", available_commands.map(Value::Array)),
        ("current_mode_id", current_mode_id.map(Value::from)),
        ("session_info", session_info),
        ("stop_reason", stop_reason.map(Value::from)),
        (
            "tool_activities",
            (!tool_activities.is_empty()).then_some(Value::Array(tool_activities)),
        ),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some((key.to_owned(), value?)))
    .collect();
    (!kiro.is_empty()).then(|| {
        Value::Object(
            [("kiro".to_owned(), Value::Object(kiro))]
                .into_iter()
                .collect(),
        )
    })
}

pub fn kiro_provider_core_acp_stop_reason(result: Option<&Value>) -> Option<String> {
    let result = result?;
    ["stopReason", "stop_reason", "status"]
        .into_iter()
        .find_map(|key| result.get(key))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

pub fn kiro_provider_core_acp_incomplete_details(
    stop_reason: Option<&str>,
) -> Option<(&'static str, &'static str)> {
    match stop_reason? {
        "max_tokens" => Some((
            "max_output_tokens",
            "Kiro stopped before end_turn because the model hit its output limit.",
        )),
        "max_turn_requests" => Some((
            "max_turn_requests",
            "Kiro stopped before end_turn because the turn hit its request limit.",
        )),
        "refusal" => Some(("refusal", "Kiro refused to continue the turn.")),
        "cancelled" => Some(("cancelled", "Kiro cancelled the turn before completion.")),
        _ => None,
    }
}

pub fn kiro_provider_core_acp_incomplete_details_value(reason: &str, message: &str) -> Value {
    json!({"reason": reason, "message": message})
}

pub fn kiro_provider_core_acp_mark_incomplete_response(
    response: &mut Value,
    reason: &str,
    message: &str,
) {
    response["status"] = Value::String("incomplete".to_string());
    response["incomplete_details"] =
        kiro_provider_core_acp_incomplete_details_value(reason, message);
}
