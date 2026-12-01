use super::log_format::{local_log_timestamp, render_text_body};
use base64::Engine;
pub(super) use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use runtime_proxy_crate::parse_plain_log_envelope;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::BTreeMap;

const MAX_DECODED_UPSTREAM_PAYLOAD_BYTES: usize = 128 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct UpstreamPayloadEvent {
    pub(crate) timestamp: String,
    pub(crate) request: Option<u64>,
    pub(crate) transport: String,
    pub(crate) route: String,
    pub(crate) profile: String,
    pub(crate) bytes: usize,
    pub(crate) logged_bytes: usize,
    pub(crate) truncated: bool,
    pub(crate) payload: String,
}

pub(crate) fn upstream_payload_event_from_runtime_line(line: &str) -> Option<UpstreamPayloadEvent> {
    if !line.contains("upstream_payload") {
        return None;
    }
    let parsed = parse_runtime_log_line(line)?;
    if parsed.event.as_deref() != Some("upstream_payload") {
        return None;
    }
    let payload_b64 = parsed.fields.get("payload_b64")?;
    let payload_bytes = BASE64_STANDARD.decode(payload_b64).ok()?;
    let bytes = parsed
        .fields
        .get("bytes")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(payload_bytes.len());
    let logged_bytes = parsed
        .fields
        .get("logged_bytes")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(payload_bytes.len());
    let truncated = parsed
        .fields
        .get("truncated")
        .is_some_and(|value| value == "true");
    let payload = readable_upstream_payload(&payload_bytes, &parsed.fields);
    Some(UpstreamPayloadEvent {
        timestamp: local_log_timestamp(&parsed.timestamp),
        request: parsed
            .fields
            .get("request")
            .and_then(|value| value.parse::<u64>().ok()),
        transport: parsed
            .fields
            .get("transport")
            .cloned()
            .unwrap_or_else(|| "-".to_string()),
        route: parsed
            .fields
            .get("route")
            .cloned()
            .unwrap_or_else(|| "-".to_string()),
        profile: parsed
            .fields
            .get("profile")
            .cloned()
            .unwrap_or_else(|| "-".to_string()),
        bytes,
        logged_bytes,
        truncated,
        payload,
    })
}

fn readable_upstream_payload(payload_bytes: &[u8], fields: &BTreeMap<String, String>) -> String {
    if let Ok(text) = std::str::from_utf8(payload_bytes)
        && upstream_payload_text_is_readable(text)
    {
        return text.to_owned();
    }

    if payload_bytes.starts_with(ZSTD_MAGIC)
        && let Ok(decoded) =
            runtime_log::decode_zstd_bounded(payload_bytes, MAX_DECODED_UPSTREAM_PAYLOAD_BYTES)
        && let Ok(text) = String::from_utf8(decoded)
        && upstream_payload_text_is_readable(&text)
    {
        return text;
    }

    if let Some(path) = upstream_payload_binary_path(fields) {
        return format!("[binary payload: path={path}]");
    }
    format!(
        "[binary payload: {}]",
        upstream_payload_binary_label(payload_bytes)
    )
}

fn upstream_payload_text_is_readable(text: &str) -> bool {
    text.chars()
        .all(|ch| !ch.is_control() || matches!(ch, '\t' | '\n' | '\r'))
}

const ZSTD_MAGIC: &[u8] = b"\x28\xb5\x2f\xfd";

fn upstream_payload_binary_label(payload: &[u8]) -> &'static str {
    const SIGNATURES: &[(&[u8], &str)] = &[
        (b"\x89PNG\r\n\x1a\n", "PNG image"),
        (b"\xff\xd8\xff", "JPEG image"),
        (b"GIF87a", "GIF image"),
        (b"GIF89a", "GIF image"),
        (b"%PDF-", "PDF document"),
        (b"PK\x03\x04", "ZIP archive"),
        (b"\x1f\x8b", "gzip stream"),
        (ZSTD_MAGIC, "zstd stream"),
    ];
    if payload.starts_with(b"RIFF") && payload.get(8..12) == Some(b"WEBP") {
        return "WebP image";
    }
    SIGNATURES
        .iter()
        .find_map(|(signature, label)| payload.starts_with(signature).then_some(*label))
        .unwrap_or("unknown binary data")
}

fn upstream_payload_binary_path(fields: &BTreeMap<String, String>) -> Option<&str> {
    const MAX_PATH_BYTES: usize = 1024 * 1024;
    let paths = [
        "path",
        "file_path",
        "local_path",
        "absolute_path",
        "image_path",
        "attachment_path",
        "uri",
    ]
    .map(|key| fields.get(key).map(String::as_str));
    assert!(
        paths
            .iter()
            .flatten()
            .all(|path| path.len() <= MAX_PATH_BYTES),
        "upstream binary path exceeds byte bounds"
    );
    // An empty first-present value owns the lookup and suppresses later keys.
    paths
        .into_iter()
        .flatten()
        .next()
        .map(str::trim)
        .filter(|path| !path.is_empty())
}

pub(crate) fn render_upstream_payload_lines(payload: &str, width: usize) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(payload) else {
        return render_text_body(payload, width);
    };

    let lines = value
        .as_object()
        .map(|object| render_upstream_payload_object(object, width))
        .unwrap_or_default();

    if lines.is_empty() {
        serde_json::to_string_pretty(&value)
            .map(|pretty| render_text_body(&pretty, width))
            .unwrap_or_else(|_| render_text_body(payload, width))
    } else {
        lines
    }
}

fn render_upstream_payload_object(
    object: &serde_json::Map<String, Value>,
    width: usize,
) -> Vec<String> {
    let mut lines = Vec::new();
    append_payload_summary(&mut lines, object, width);
    append_payload_metadata(&mut lines, object, width);
    if let Some(instructions) = object.get("instructions").and_then(Value::as_str) {
        push_text_block(&mut lines, "instructions", instructions, width);
    }
    if let Some(input) = object.get("input") {
        render_input_value(&mut lines, input, width);
    }
    if let Some(tools) = object.get("tools").and_then(Value::as_array) {
        let names = tools.iter().filter_map(tool_name).collect::<Vec<_>>();
        let summary = if names.is_empty() {
            format!("tools: {}", tools.len())
        } else {
            format!("tools: {} {}", tools.len(), names.join(", "))
        };
        push_wrapped_line(&mut lines, &summary, width);
    }
    lines
}

fn append_payload_summary(
    lines: &mut Vec<String>,
    object: &serde_json::Map<String, Value>,
    width: usize,
) {
    let mut summary = [
        "model",
        "stream",
        "store",
        "tool_choice",
        "parallel_tool_calls",
        "prompt_cache_key",
    ]
    .into_iter()
    .filter_map(|key| {
        object
            .get(key)
            .and_then(short_json_value)
            .map(|value| format!("{key}={value}"))
    })
    .collect::<Vec<_>>();
    if let Some(effort) = object
        .get("reasoning")
        .and_then(Value::as_object)
        .and_then(|reasoning| reasoning.get("effort"))
        .and_then(Value::as_str)
    {
        summary.push(format!("effort={effort}"));
    }
    let mut has_compaction = object.contains_key("compaction");
    if let Some(input) = object.get("input").and_then(Value::as_array) {
        let mut images = 0;
        let mut audio = 0;
        for item in input {
            images += usize::from(input_item_contains_type(item, "input_image"));
            audio += usize::from(input_item_contains_type(item, "input_audio"));
            has_compaction |= item.get("type").and_then(Value::as_str) == Some("compaction");
        }
        summary.push(format!("input_items={}", input.len()));
        if images > 0 {
            summary.push(format!("images={images}"));
        }
        if audio > 0 {
            summary.push(format!("audio={audio}"));
        }
    }
    if let Some(tools) = object.get("tools").and_then(Value::as_array) {
        summary.push(format!("tools={}", tools.len()));
    }
    if object.contains_key("previous_response_id") {
        summary.push("continuation=previous_response".to_string());
    }
    if has_compaction {
        summary.push("compaction=yes".to_string());
    }
    if !summary.is_empty() {
        push_wrapped_line(lines, &summary.join(" "), width);
    }
}

fn input_item_contains_type(value: &Value, expected: &str) -> bool {
    value
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|item_type| item_type == expected)
        || value
            .get("content")
            .and_then(Value::as_array)
            .is_some_and(|content| {
                content.iter().any(|item| {
                    item.get("type")
                        .and_then(Value::as_str)
                        .is_some_and(|item_type| item_type == expected)
                })
            })
}

fn append_payload_metadata(
    lines: &mut Vec<String>,
    object: &serde_json::Map<String, Value>,
    width: usize,
) {
    let Some(metadata) = object.get("client_metadata").and_then(Value::as_object) else {
        return;
    };
    let fields = [
        "session_id",
        "thread_id",
        "turn_id",
        "context_window_id",
        "x-codex-window-id",
        "x-codex-installation-id",
    ]
    .into_iter()
    .filter_map(|key| {
        metadata.get(key).and_then(Value::as_str).map(|value| {
            if key == "context_window_id" {
                format!("ctx={}", value.get(..4).unwrap_or(value))
            } else {
                format!("{key}={value}")
            }
        })
    })
    .collect::<Vec<_>>();
    if !fields.is_empty() {
        push_wrapped_line(
            lines,
            &format!("client_metadata: {}", fields.join(" ")),
            width,
        );
    }
}

fn render_input_value(lines: &mut Vec<String>, input: &Value, width: usize) {
    match input {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                render_input_item(lines, index, item, width);
            }
        }
        Value::String(text) => push_text_block(lines, "input", text, width),
        _ => push_text_block(lines, "input", &readable_json_value(input), width),
    }
}

fn render_input_item(lines: &mut Vec<String>, index: usize, item: &Value, width: usize) {
    let Some(object) = item.as_object() else {
        push_text_block(
            lines,
            &format!("input[{index}]"),
            &readable_json_value(item),
            width,
        );
        return;
    };

    let item_type = object
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("message");
    let role = object
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or(item_type);
    match item_type {
        "function_call" => {
            let name = object.get("name").and_then(Value::as_str).unwrap_or("tool");
            let text = object
                .get("arguments")
                .map(readable_json_string_or_value)
                .unwrap_or_default();
            push_text_block(
                lines,
                &format!("input[{index}] tool-call:{name}"),
                &text,
                width,
            );
        }
        "function_call_output" => {
            let text = object
                .get("output")
                .map(readable_json_string_or_value)
                .unwrap_or_default();
            push_text_block(lines, &format!("input[{index}] tool-output"), &text, width);
        }
        _ => {
            let mut text = String::new();
            if let Some(content) = object.get("content") {
                append_readable_content(&mut text, content);
            }
            if text.is_empty() {
                text = object
                    .get("text")
                    .and_then(Value::as_str)
                    .map_or_else(|| readable_json_value(item), str::to_string);
            }
            push_text_block(lines, &format!("input[{index}] {role}"), &text, width);
        }
    }
}

fn append_readable_content(output: &mut String, value: &Value) {
    if let Value::Array(items) = value {
        for item in items {
            append_readable_content(output, item);
        }
        return;
    }
    if let Value::Object(fields) = value
        && let Some(content) = ["text", "content", "input_text", "output_text"]
            .into_iter()
            .find_map(|key| fields.get(key))
    {
        append_readable_content(output, content);
        return;
    }
    let text = match value.as_str() {
        Some(text) if text.trim().is_empty() => return,
        Some(text) => Cow::Borrowed(text),
        None => Cow::Owned(readable_json_value(value)),
    };
    if !output.is_empty() {
        output.push('\n');
    }
    output.push_str(&text);
}

fn readable_json_string_or_value(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return serde_json::from_str::<Value>(text)
            .ok()
            .and_then(|value| serde_json::to_string_pretty(&value).ok())
            .unwrap_or_else(|| text.to_string());
    }
    readable_json_value(value)
}

fn readable_json_value(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

fn short_json_value(value: &Value) -> Option<String> {
    match value {
        Value::String(value) if value.len() <= 80 => Some(value.clone()),
        Value::String(value) => Some(format!("{}...", value.chars().take(77).collect::<String>())),
        Value::Bool(value) => Some(value.to_string()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn tool_name(value: &Value) -> Option<&str> {
    let object = value.as_object()?;
    object.get("name").and_then(Value::as_str).or_else(|| {
        object
            .get("function")
            .and_then(|function| function.get("name"))
            .and_then(Value::as_str)
    })
}

fn push_text_block(lines: &mut Vec<String>, label: &str, text: &str, width: usize) {
    lines.push(format!("{label}:"));
    for line in render_text_body(text, width) {
        lines.push(format!("  {line}"));
    }
}

fn push_wrapped_line(lines: &mut Vec<String>, text: &str, width: usize) {
    lines.extend(render_text_body(text, width));
}

pub(super) struct ParsedRuntimeLogLine {
    pub(super) timestamp: String,
    pub(super) event: Option<String>,
    pub(super) fields: BTreeMap<String, String>,
}

pub(super) fn parse_runtime_log_line(line: &str) -> Option<ParsedRuntimeLogLine> {
    if line.trim_start().starts_with('{') {
        let value = serde_json::from_str::<serde_json::Value>(line).ok()?;
        let timestamp = value
            .get("timestamp")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("-")
            .to_string();
        let event = value
            .get("event")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let fields = value
            .get("fields")
            .and_then(serde_json::Value::as_object)
            .map(|fields| {
                fields
                    .iter()
                    .filter_map(|(key, value)| {
                        runtime_json_log_field_value(value).map(|value| (key.clone(), value))
                    })
                    .collect()
            })
            .unwrap_or_default();
        return Some(ParsedRuntimeLogLine {
            timestamp,
            event,
            fields,
        });
    }

    let envelope = parse_plain_log_envelope(line);
    let timestamp = envelope.timestamp?;
    let parsed = runtime_proxy_crate::runtime_proxy_parse_log_message(envelope.message);
    Some(ParsedRuntimeLogLine {
        timestamp: timestamp.to_string(),
        event: parsed.event().map(str::to_string),
        fields: parsed.fields_map(),
    })
}

fn runtime_json_log_field_value(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(value) => Some(value.clone()),
        serde_json::Value::Number(value) => Some(value.to_string()),
        serde_json::Value::Bool(value) => Some(value.to_string()),
        serde_json::Value::Null | serde_json::Value::Array(_) | serde_json::Value::Object(_) => {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BASE64_STANDARD, local_log_timestamp, readable_upstream_payload,
        render_upstream_payload_lines, upstream_payload_event_from_runtime_line,
    };
    use base64::Engine;
    use std::collections::BTreeMap;

    #[test]
    fn runtime_log_envelopes_require_brackets_and_keep_the_first_delimiter() {
        for line in [
            "event profile=alpha",
            "prefix] event profile=alpha",
            "[unterminated",
            "[x]event",
        ] {
            assert!(super::parse_runtime_log_line(line).is_none(), "{line:?}");
        }
        let parsed =
            super::parse_runtime_log_line("[β]  event profile=alpha] later=value ").unwrap();
        assert_eq!(parsed.timestamp, "β");
        assert_eq!(parsed.event.as_deref(), Some("event"));
        assert_eq!(
            parsed.fields,
            std::collections::BTreeMap::from([
                ("profile".to_string(), "alpha]".to_string()),
                ("later".to_string(), "value".to_string()),
            ])
        );
        let empty = super::parse_runtime_log_line("[] ").unwrap();
        assert_eq!(empty.timestamp, "");
        assert_eq!(empty.event, None);
        assert!(empty.fields.is_empty());
    }

    #[test]
    fn parses_upstream_payload_events() {
        let payload = br#"{"input":"hello <EMAIL_ADDRESS>"}"#;
        let encoded = BASE64_STANDARD.encode(payload);
        let line = format!(
            "[2026-06-20 12:00:00.000 +07:00] upstream_payload request=9 transport=websocket route=websocket profile=main bytes=35 logged_bytes=35 truncated=false payload_b64={encoded}"
        );

        let event = upstream_payload_event_from_runtime_line(&line).unwrap();
        assert_eq!(
            event.timestamp,
            local_log_timestamp("2026-06-20 12:00:00.000 +07:00")
        );
        assert_eq!(event.request, Some(9));
        assert_eq!(event.transport, "websocket");
        assert_eq!(event.route, "websocket");
        assert_eq!(event.profile, "main");
        assert_eq!(event.payload, "{\"input\":\"hello <EMAIL_ADDRESS>\"}");
        assert!(!event.truncated);
    }

    #[test]
    fn parses_json_format_upstream_payload_events() {
        let payload = br#"{"input":"hello <EMAIL_ADDRESS>"}"#;
        let encoded = BASE64_STANDARD.encode(payload);
        let line = serde_json::json!({
            "timestamp": "2026-06-20 12:00:00.000 +07:00",
            "event": "upstream_payload",
            "fields": {
                "request": "9",
                "transport": "websocket",
                "route": "websocket",
                "profile": "main",
                "bytes": "35",
                "logged_bytes": "35",
                "truncated": "false",
                "payload_b64": encoded,
            }
        })
        .to_string();

        let event = upstream_payload_event_from_runtime_line(&line).unwrap();
        assert_eq!(event.request, Some(9));
        assert_eq!(event.payload, "{\"input\":\"hello <EMAIL_ADDRESS>\"}");
    }

    #[test]
    fn decodes_zstd_upstream_payload_events() {
        let payload = br#"{"model":"gpt-5-codex","input":"hello"}"#;
        let compressed = zstd::stream::encode_all(payload.as_slice(), 0).unwrap();
        let encoded = BASE64_STANDARD.encode(&compressed);
        let line = format!(
            "[2026-06-20 12:00:00.000 +07:00] upstream_payload request=9 transport=http route=responses profile=main bytes={} logged_bytes={} truncated=false payload_b64={encoded}",
            compressed.len(),
            compressed.len()
        );

        let event = upstream_payload_event_from_runtime_line(&line).unwrap();

        assert_eq!(event.payload, String::from_utf8_lossy(payload));
        assert_eq!(
            render_upstream_payload_lines(&event.payload, 80)[0],
            "model=gpt-5-codex"
        );
    }

    #[test]
    fn summarizes_binary_payloads_instead_of_lossy_text() {
        let payload = b"\x89PNG\r\n\x1a\n\0\x01\x02\x03";
        let encoded = BASE64_STANDARD.encode(payload);
        let line = format!(
            "[2026-06-20 12:00:00.000 +07:00] upstream_payload request=9 transport=websocket route=websocket profile=main bytes={} logged_bytes={} truncated=false payload_b64={encoded}",
            payload.len(),
            payload.len()
        );

        let event = upstream_payload_event_from_runtime_line(&line).unwrap();

        assert_eq!(event.payload, "[binary payload: PNG image]");
        assert!(!event.payload.contains('\u{fffd}'));
        assert!(
            !render_upstream_payload_lines(&event.payload, 80)
                .join("\n")
                .contains('\u{fffd}')
        );
    }

    #[test]
    fn upstream_payload_prefers_readable_text_and_rejects_c1_controls() {
        let fields = BTreeMap::new();
        assert_eq!(
            readable_upstream_payload(b"GIF89a\t\n\r", &fields),
            "GIF89a\t\n\r"
        );
        assert_eq!(
            readable_upstream_payload("payload\u{85}".as_bytes(), &fields),
            "[binary payload: unknown binary data]",
        );
    }

    #[test]
    fn summarizes_binary_payloads_with_path_when_available() {
        let payload = b"\xff\xd8\xff\xe0\0\x10JFIF";
        let encoded = BASE64_STANDARD.encode(payload);
        let line = format!(
            "[2026-06-20 12:00:00.000 +07:00] upstream_payload request=9 transport=websocket route=websocket profile=main bytes={} logged_bytes={} truncated=false path=/tmp/screenshot.jpg payload_b64={encoded}",
            payload.len(),
            payload.len()
        );

        let event = upstream_payload_event_from_runtime_line(&line).unwrap();

        assert_eq!(event.payload, "[binary payload: path=/tmp/screenshot.jpg]");
        assert!(!event.payload.contains('\u{fffd}'));
    }

    #[test]
    fn renders_upstream_payload_as_readable_blocks() {
        let payload = serde_json::json!({
            "model": "gpt-5-codex",
            "stream": true,
            "input": [
                {
                    "type": "message",
                    "role": "user",
                    "content": [
                        {
                            "type": "input_text",
                            "text": "Please inspect the latest runtime log and make upstream output readable."
                        }
                    ]
                },
                {
                    "type": "function_call",
                    "name": "exec_command",
                    "arguments": "{\"cmd\":\"pwd\",\"workdir\":\"/repo\"}"
                }
            ],
            "tools": [
                { "type": "function", "name": "exec_command" },
                { "type": "function", "name": "view_image" }
            ],
            "client_metadata": {
                "session_id": "session-1",
                "thread_id": "thread-1",
                "turn_id": "turn-1"
            }
        })
        .to_string();

        let lines = render_upstream_payload_lines(&payload, 88);
        let rendered = lines.join("\n");

        assert!(rendered.contains("model=gpt-5-codex stream=true"));
        assert!(rendered.contains("client_metadata: session_id=session-1 thread_id=thread-1"));
        assert!(rendered.contains("input[0] user:"));
        assert!(rendered.contains("Please inspect the latest runtime log"));
        assert!(rendered.contains("input[1] tool-call:exec_command:"));
        assert!(rendered.contains("\"cmd\": \"pwd\""));
        assert!(rendered.contains("tools: 2 exec_command, view_image"));
    }

    #[test]
    fn pretty_prints_unknown_json_payloads() {
        let lines = render_upstream_payload_lines(r#"{"outer":{"inner":"value"}}"#, 80);
        let rendered = lines.join("\n");

        assert!(rendered.contains("\"outer\": {"));
        assert!(rendered.contains("\"inner\": \"value\""));
    }
}

#[cfg(test)]
mod binary_path_tests {
    use super::*;

    #[test]
    fn upstream_binary_path_priority_does_not_fall_through_empty() {
        let fields = BTreeMap::from([
            ("file_path".to_owned(), " /tmp/later.json ".to_owned()),
            ("uri".to_owned(), "https://example.test/raw".to_owned()),
        ]);
        assert_eq!(
            upstream_payload_binary_path(&fields),
            Some("/tmp/later.json")
        );

        let mut fields = fields;
        fields.insert("path".to_owned(), " \u{2003} \u{00a0} ".to_owned());
        assert_eq!(upstream_payload_binary_path(&fields), None);
        fields.insert("path".to_owned(), " 雪/metadata.json ".to_owned());
        assert_eq!(
            upstream_payload_binary_path(&fields),
            Some("雪/metadata.json")
        );
        assert_eq!(upstream_payload_binary_path(&BTreeMap::new()), None);
    }

    #[test]
    #[should_panic(expected = "upstream binary path exceeds byte bounds")]
    fn upstream_binary_path_checks_all_present_fields_before_selection() {
        let fields = BTreeMap::from([
            ("path".to_owned(), "/home/test-user/payload.json".to_owned()),
            ("uri".to_owned(), "x".repeat(1024 * 1024 + 1)),
        ]);
        upstream_payload_binary_path(&fields);
    }
}
