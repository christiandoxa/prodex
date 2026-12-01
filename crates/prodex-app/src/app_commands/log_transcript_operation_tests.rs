use super::super::{
    log_transcript_text::normalize_transcript_safe_text, transcript_events_from_session_line,
};
use serde_json::{Value, json};

fn show(record_type: &str, event_type: &str, mut payload: Value) -> Vec<(String, String)> {
    payload
        .as_object_mut()
        .unwrap()
        .insert("type".to_string(), json!(event_type));
    transcript_events_from_session_line(
        &json!({"type": record_type, "payload": payload}).to_string(),
    )
    .into_iter()
    .map(|event| (event.source, event.text))
    .collect()
}

#[test]
fn operation_projection_preserves_alias_priority_and_inferred_subagent_status() {
    assert_eq!(
        show(
            "event_msg",
            "sub_agent_completed",
            json!({
                "server": 42, "server_label": "\u{2003}", "server_name": "fallback",
                "tool": null, "tool_name": "shell", "name": "", "status": " ", "phase": "running",
            })
        ),
        vec![(
            "agent".to_string(),
            "server=fallback tool=shell phase=running status=completed".to_string()
        )]
    );
    assert_eq!(
        show(
            "event_msg",
            "subagent_failed",
            json!({"status": "explicit"})
        ),
        vec![("agent".to_string(), "status=explicit".to_string())]
    );
    assert_eq!(
        show("event_msg", "subagent_", json!({})),
        vec![("agent".to_string(), "status=".to_string())]
    );
    for record in ["event_msg", "response_item"] {
        assert_eq!(
            show(record, "mcp_tool_call_begin", json!({})),
            vec![("mcp".to_string(), "mcp tool call begin".to_string())]
        );
    }
}

#[test]
fn operation_projection_preserves_scalar_types_json_spelling_and_output_order() {
    assert_eq!(show("event_msg", "command_execution_completed", json!({
        "status": "failed", "exit_code": -7, "exit_status": false, "reason": ["ignored"],
        "duration_ms": 1.5, "message": "Bearer FAKE", "stdout": {"b": true, "a": "ok"},
        "stderr": ["one", 2], "output": "line\0tail",
    })), vec![("error".to_string(), "status=failed exit_code=-7 exit_status=false duration_ms=1.5 message=Bearer <redacted> stdout:\n{\"a\":\"ok\",\"b\":true} stderr:\n[\"one\",2]".to_string())]);
    assert_eq!(
        show(
            "event_msg",
            "task_complete",
            json!({"status": false, "stdout": []})
        ),
        vec![(
            "terminal".to_string(),
            "status=false stdout:\n[]".to_string()
        )]
    );
    assert_eq!(
        show(
            "event_msg",
            "exec_command_end",
            json!({"message": null, "stderr": "\u{3000}"})
        ),
        vec![("terminal".to_string(), "exec command end".to_string())]
    );
}

#[test]
fn operation_projection_keeps_redacted_protocol_values_and_existing_unicode_bound() {
    let long = "東京🧭".repeat(512);
    let expected = format!("name={}… status=Bearer <redacted>", "東京🧭".repeat(64));
    assert_eq!(
        show(
            "event_msg",
            "mcp_tool_call",
            json!({"name": long, "status": "Bearer FAKE"})
        ),
        vec![("mcp".to_string(), expected)]
    );
}

#[test]
fn operation_projection_keeps_large_container_output_and_final_text_bound() {
    let output = json!({"authorization": "Bearer FAKE", "text": "東京🧭\0\n".repeat(8192)});
    let native = redaction::redaction_redact_secret_like_text(&output.to_string());
    let native = normalize_transcript_safe_text(&native);
    let expected = normalize_transcript_safe_text(&format!("stdout:\n{native}"));
    assert_eq!(
        show("event_msg", "task_complete", json!({"stdout": output})),
        vec![("terminal".to_string(), expected.clone())]
    );
    assert!(expected.len() <= 65_536 && expected.ends_with(" …[truncated]"));
    assert!(!expected.contains("FAKE"));
}

#[test]
fn operation_classification_keeps_protocol_precedence_and_explicit_response_items() {
    for (record, operation, payload, source, text) in [
        (
            "event_msg",
            "mcp_tool_call",
            json!({"status":"failed"}),
            "mcp",
            "status=failed",
        ),
        (
            "event_msg",
            "turn_failed",
            json!({}),
            "error",
            "turn failed",
        ),
        (
            "event_msg",
            "command_status_update",
            json!({"status":"ok"}),
            "terminal",
            "status=ok",
        ),
        (
            "response_item",
            "sub_agent_tool_call",
            json!({}),
            "agent",
            "status=tool_call",
        ),
        (
            "response_item",
            "computer_call",
            json!({}),
            "tool",
            "computer call",
        ),
        (
            "event_msg",
            "x_sub_agent_mcp_tool_call",
            json!({}),
            "mcp",
            "x sub agent mcp tool call",
        ),
    ] {
        assert_eq!(
            show(record, operation, payload),
            vec![(source.into(), text.into())]
        );
    }
    assert!(show("response_item", "vendor_tool_call", json!({})).is_empty());
}

#[test]
fn operation_projection_validates_values_and_tool_names_before_rendering() {
    assert_eq!(
        show(
            "event_msg",
            "mcp_tool_call",
            json!({"name": format!("{}\u{0085}", "é".repeat(193)), "phase": "started"})
        ),
        vec![("mcp".into(), "phase=started".into())]
    );
    for (name, expected) in [
        ("", "tool".to_string()),
        ("mcp.模型:call", "mcp.__:call".to_string()),
        (&"x".repeat(120), "x".repeat(96)),
    ] {
        assert_eq!(
            show(
                "response_item",
                "function_call",
                json!({"name": name, "arguments":"value"})
            ),
            vec![(format!("tool-call:{expected}"), "value".into())]
        );
    }
}
