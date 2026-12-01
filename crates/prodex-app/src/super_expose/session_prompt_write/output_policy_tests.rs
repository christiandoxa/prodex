use super::{
    MAX_OUTPUT_CURSOR_BYTES, MAX_OUTPUT_CURSOR_EVENT_INDEX, OUTPUT_CURSOR_VERSION,
    OUTPUT_VERIFY_MAX_LINE_BYTES, OutputCursor, SessionPromptWriteError, decode_output_cursor,
    exact_user_message_line, output_event_from_transcript, output_line_plan,
};
use crate::app_commands::TranscriptEvent;
use base64::Engine as _;
use prodex_mojo_core::session_cli_policy::SessionPromptWriteOutputLineAction::{
    Malformed, Oversized, Process,
};
use serde_json::json;

#[test]
fn decoded_exact_delivery_keeps_serde_escaping_duplicates_and_part_precedence() {
    let mut record = json!({"type":"response_item", "payload":{
        "type":"message", "role":"user", "content":[
            {"text":"  東京🧭\0\"\\ ", "content":"ignored"}, {"content":"\nend "}
        ]
    }});
    let expected = "  東京🧭\0\"\\ \n\nend ";
    assert!(exact_user_message_line(&serde_json::to_vec(&record).unwrap(), expected).unwrap());
    assert!(
        !exact_user_message_line(&serde_json::to_vec(&record).unwrap(), expected.trim()).unwrap()
    );
    record["payload"]["content"][0]["text"] = serde_json::Value::Null;
    assert!(
        !exact_user_message_line(&serde_json::to_vec(&record).unwrap(), "ignored\n\nend ").unwrap()
    );
    record["payload"]["content"] = json!([{"text":""}, {"text":""}]);
    assert!(exact_user_message_line(&serde_json::to_vec(&record).unwrap(), "\n").unwrap());
    record["payload"]["content"] = json!([]);
    assert!(!exact_user_message_line(&serde_json::to_vec(&record).unwrap(), "").unwrap());
    for (line, expected) in [
        (
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"old","message":"last"}}"#,
            true,
        ),
        (
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"last","message":null}}"#,
            false,
        ),
        (
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"last"},"unused":1e400}"#,
            false,
        ),
        (
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"last"},"unused":1e30}"#,
            true,
        ),
    ] {
        assert_eq!(
            exact_user_message_line(line.as_bytes(), "last").unwrap(),
            expected
        );
    }
    assert!(!exact_user_message_line(b"\xff\n", "").unwrap());
    assert!(!exact_user_message_line(b"{", "").unwrap());
}

#[test]
fn decoded_visible_user_exemption_keeps_metadata_types_and_ignores_content_shape() {
    let mut record = json!({"type":"response_item","payload":{
        "type":"message", "role":"user", "padding":"x".repeat(70_000)
    }});
    assert_eq!(
        output_line_plan(&serde_json::to_vec(&record).unwrap(), false),
        Ok(Process)
    );
    assert!(!exact_user_message_line(&serde_json::to_vec(&record).unwrap(), "").unwrap());
    for (kinds, expected) in [
        (json!(["user.text"]), Process),
        (json!([]), Oversized),
        (json!(["user.text", 1]), Oversized),
        (json!(["internal"]), Oversized),
        (json!(null), Process),
        (json!({}), Process),
        (json!("internal"), Process),
    ] {
        record["payload"]["internal_chat_message_metadata_passthrough"] =
            json!({"content_item_kinds":kinds});
        assert_eq!(
            output_line_plan(&serde_json::to_vec(&record).unwrap(), false),
            Ok(expected)
        );
    }
    record["payload"]["role"] = json!("assistant");
    assert_eq!(
        output_line_plan(&serde_json::to_vec(&record).unwrap(), false),
        Ok(Oversized)
    );
    record["type"] = json!("event_msg");
    record["payload"]["type"] = json!("user_message");
    record["payload"]["message"] = json!("visible");
    record["payload"]["internal_chat_message_metadata_passthrough"] =
        json!({"content_item_kinds":[]});
    assert_eq!(
        output_line_plan(&serde_json::to_vec(&record).unwrap(), false),
        Ok(Process)
    );
}

#[test]
fn decoded_record_shape_keeps_missing_null_scalar_and_known_record_contracts() {
    for (record, expected) in [
        (
            json!({"type":"event_msg", "payload":{"type":"unknown"}}),
            Process,
        ),
        (json!({"type":"response_item", "payload":{}}), Malformed),
        (json!({"type":"session_meta", "payload":{}}), Process),
        (json!({"type":"turn_context", "payload":[]}), Malformed),
        (json!({"type":"unknown", "payload":null}), Process),
        (json!({"type":1, "payload":false}), Process),
        (json!({"payload":[]}), Process),
        (json!({"type":"unknown"}), Malformed),
        (json!(null), Malformed),
    ] {
        assert_eq!(
            output_line_plan(&serde_json::to_vec(&record).unwrap(), false),
            Ok(expected)
        );
    }
    assert_eq!(output_line_plan(b"{", false), Ok(Malformed));
}

#[test]
fn decoded_exact_delivery_preserves_raw_line_bound_including_newline() {
    let expected = "\t".repeat(65_536);
    let mut line = serde_json::to_vec(&json!({"type":"event_msg", "payload":{
        "type":"user_message", "message":expected
    }}))
    .unwrap();
    line.resize(OUTPUT_VERIFY_MAX_LINE_BYTES - 1, b' ');
    line.push(b'\n');
    assert!(exact_user_message_line(&line, &expected).unwrap());
    line.push(b' ');
    assert!(!exact_user_message_line(&line, &expected).unwrap());
}

#[test]
fn transcript_output_projects_only_visible_sources_with_tool_status_and_name() {
    for (source, kind, name, status) in [
        ("assistant", "assistant", None, None),
        ("user", "user", None, None),
        ("mcp", "mcp", None, None),
        ("agent", "agent", None, None),
        ("tool", "tool", None, None),
        ("terminal", "terminal", None, None),
        ("error", "error", None, None),
        ("tool-call:", "tool", Some(""), Some("started")),
        ("tool-call:東京", "tool", Some("東京"), Some("started")),
        ("tool-output", "tool", None, Some("completed")),
    ] {
        let event = output_event_from_transcript(
            7,
            TranscriptEvent {
                timestamp: "synthetic time".to_string(),
                source: source.to_string(),
                text: "visible".to_string(),
            },
        )
        .unwrap();
        assert_eq!(event.sequence, 7);
        assert_eq!(event.kind, kind);
        assert_eq!(event.name.as_deref(), name);
        assert_eq!(event.status.as_deref(), status);
        assert_eq!(event.text, "visible");
    }
    for source in [
        "reasoning",
        "session-context",
        "prompt-engineering",
        "Tool-output",
        "",
    ] {
        assert!(
            output_event_from_transcript(
                8,
                TranscriptEvent {
                    timestamp: "-".to_string(),
                    source: source.to_string(),
                    text: "hidden".to_string(),
                }
            )
            .is_none()
        );
    }
}

#[test]
fn transcript_output_redacts_before_truncating_at_utf8_boundaries() {
    let event = output_event_from_transcript(
        1,
        TranscriptEvent {
            timestamp: "é".repeat(129),
            source: format!("tool-call:{}", "🧭".repeat(257)),
            text: format!("Bearer FAKE\n{}tail", "🧭".repeat(3_000)),
        },
    )
    .unwrap();
    assert_eq!(event.timestamp, "é".repeat(128));
    assert_eq!(event.name, Some("🧭".repeat(256)));
    assert!(event.text.starts_with("Bearer <redacted>\n🧭"));
    assert!(event.text.ends_with(" …[text_truncated]"));
    assert!(event.text.len() <= 8_192 && event.text.len() >= 8_189);

    let text = "x".repeat(8_192);
    let exact = output_event_from_transcript(
        2,
        TranscriptEvent {
            timestamp: "-".to_string(),
            source: "assistant".to_string(),
            text: text.clone(),
        },
    )
    .unwrap();
    assert_eq!(exact.text, text);
}

#[test]
fn output_cursor_decoding_requires_identity_fields_and_bounds_event_index() {
    let mut cursor = OutputCursor {
        version: OUTPUT_CURSOR_VERSION,
        prodex_pid: 42,
        codex_pid: 43,
        prodex_birth: "prodex-birth".into(),
        codex_birth: "codex-birth".into(),
        thread_id: "00000000-0000-4000-8000-000000000001".into(),
        source_id: "source".into(),
        offset: 0,
        event_index: MAX_OUTPUT_CURSOR_EVENT_INDEX,
        checkpoint_id: "checkpoint".into(),
    };
    let encode = |cursor: &OutputCursor| {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(serde_json::to_vec(cursor).unwrap())
    };
    assert_eq!(
        decode_output_cursor(&encode(&cursor)).unwrap().event_index,
        MAX_OUTPUT_CURSOR_EVENT_INDEX
    );
    for invalid in ["".to_owned(), "a".repeat(MAX_OUTPUT_CURSOR_BYTES + 1)] {
        assert!(matches!(
            decode_output_cursor(&invalid),
            Err(SessionPromptWriteError::InvalidCursor)
        ));
    }
    cursor.event_index += 1;
    assert!(matches!(
        decode_output_cursor(&encode(&cursor)),
        Err(SessionPromptWriteError::InvalidCursor)
    ));
    cursor.event_index = 0;
    cursor.prodex_birth.clear();
    assert!(matches!(
        decode_output_cursor(&encode(&cursor)),
        Err(SessionPromptWriteError::InvalidCursor)
    ));
}
