use std::borrow::Cow;

use super::{
    KIRO_KERNEL_MAX_BYTES, KIRO_RESPONSE_MAX_BYTES, KIRO_RESPONSE_MAX_OUTPUT_BYTES, KernelError,
};
use crate::json_scan::{escaped_char, output::JsonOutput, raw, root_value_span};

/// Rewrites a Kiro Responses document into an Anthropic message.
pub fn kiro_rewrite_anthropic_response_json(
    input: &str,
    requested_model: &str,
) -> Result<Vec<u8>, KernelError> {
    if input.len() > KIRO_RESPONSE_MAX_BYTES || requested_model.len() > KIRO_KERNEL_MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let root = &input[root_value_span(input.as_bytes()).ok_or(KernelError::InvalidInput)?];
    let [id, output, usage, incomplete, metadata] = raw::last_members(
        root,
        ["id", "output", "usage", "incomplete_details", "metadata"],
    );
    let output = output
        .filter(|output| output.starts_with('['))
        .unwrap_or("[]");
    let [input_tokens, output_tokens] = usage.map_or([None; 2], |usage| {
        raw::last_members(usage, ["input_tokens", "output_tokens"])
    });
    let reason = incomplete
        .and_then(|details| raw::last_member(details, "reason"))
        .or_else(|| {
            metadata
                .and_then(|metadata| raw::last_member(metadata, "kiro"))
                .and_then(|kiro| raw::last_member(kiro, "stop_reason"))
        });

    let mut writer = JsonOutput::new(KIRO_RESPONSE_MAX_OUTPUT_BYTES);
    writer.append(br#"{"id":"#)?;
    writer.append(id.unwrap_or("\"msg_kiro\"").as_bytes())?;
    writer.append(br#","type":"message","role":"assistant","model":"#)?;
    writer.quoted(requested_model)?;
    writer.append(br#","content":["#)?;
    let first = writer.position();
    let mut message = None;
    let mut message_seen = false;

    for item in raw::array_entries(output, 0)? {
        let item = item?;
        match raw::last_member(item, "type") {
            Some("\"message\"") if !message_seen => {
                message_seen = true;
                message = raw::last_member(item, "content");
            }
            Some("\"function_call\"") => {
                let [call_id, name, arguments] =
                    raw::last_members(item, ["call_id", "name", "arguments"]);
                writer.separator(first)?;
                writer.append(br#"{"type":"tool_use","id":"#)?;
                writer.append(call_id.unwrap_or("\"call_kiro\"").as_bytes())?;
                writer.append(br#","name":"#)?;
                writer.append(name.unwrap_or("\"tool_call\"").as_bytes())?;
                writer.append(br#","input":"#)?;
                let decoded = arguments
                    .and_then(raw::string_body)
                    .map(decode_arguments)
                    .transpose()?;
                let arguments = decoded
                    .as_deref()
                    .filter(|value| root_value_span(value.as_bytes()).is_some())
                    .unwrap_or("{}");
                writer.append(arguments.as_bytes())?;
                writer.append(b"}")?;
            }
            _ => {}
        }
    }

    let has_tools = writer.position() > first;
    if let Some(content) = message {
        let mut started = false;
        visit_content(content, 0, &mut |text| {
            if !started {
                writer.separator(first)?;
                writer.append(br#"{"type":"text","text":""#)?;
                started = true;
            }
            writer.append(text.as_bytes())
        })?;
        if started {
            writer.append(br#""}"#)?;
        }
    }
    let stop = if has_tools {
        "tool_use"
    } else {
        match reason {
            Some("\"max_output_tokens\"" | "\"max_tokens\"") => "max_tokens",
            Some("\"tool_use\"") => "tool_use",
            _ => "end_turn",
        }
    };
    writer.append(br#"],"stop_reason":"#)?;
    writer.quoted(stop)?;
    writer.append(br#","stop_sequence":null,"usage":{"input_tokens":"#)?;
    writer.append(input_tokens.unwrap_or("0").as_bytes())?;
    writer.append(br#","output_tokens":"#)?;
    writer.append(output_tokens.unwrap_or("0").as_bytes())?;
    writer.append(b"}}")?;
    writer.finish(Ok(()))
}

fn decode_arguments(raw: &str) -> Result<Cow<'_, str>, KernelError> {
    let Some((prefix, escape)) = raw.split_once('\\') else {
        return Ok(Cow::Borrowed(raw));
    };
    let mut result = String::with_capacity(raw.len());
    result.push_str(prefix);
    let mut tail = escape;
    loop {
        let (ch, rest) = escaped_char(tail.as_bytes()).ok_or(KernelError::InvalidInput)?;
        result.push(ch);
        tail = &tail[tail.len() - rest.len()..];
        let Some((literal, escape)) = tail.split_once('\\') else {
            result.push_str(tail);
            return Ok(Cow::Owned(result));
        };
        result.push_str(literal);
        tail = escape;
    }
}

fn visit_content(
    value: &str,
    depth: usize,
    write: &mut impl FnMut(&str) -> Result<(), KernelError>,
) -> Result<(), KernelError> {
    if depth > 128 {
        return Err(KernelError::InvalidInput);
    }
    if let Some(text) = raw::string_body(value) {
        if !text.is_empty() {
            write(text)?;
        }
    } else if value.starts_with('[') {
        for item in raw::array_entries(value, depth + 1)? {
            visit_content(item?, depth + 1, write)?;
        }
    } else if value.starts_with('{') {
        let [text, content] = raw::last_members(value, ["text", "content"]);
        if let Some(value) = text.filter(|text| text.starts_with('"')).or(content) {
            visit_content(value, depth + 1, write)?;
        }
    }
    Ok(())
}

/// Projects an Anthropic message into its ordered SSE envelope.
pub fn kiro_anthropic_sse_body(input: &str) -> Result<Vec<u8>, KernelError> {
    // The previous encoder reserved 4 KiB before applying its eightfold bound.
    const MAX_INPUT_BYTES: usize = (KIRO_RESPONSE_MAX_OUTPUT_BYTES - 4096) / 8;
    if input.len() > MAX_INPUT_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let root = &input[root_value_span(input.as_bytes()).ok_or(KernelError::InvalidInput)?];
    let members = raw::object_spans(root.as_bytes(), 0)?;
    let mut writer = JsonOutput::new(KIRO_RESPONSE_MAX_OUTPUT_BYTES);
    let mut content = None;
    let mut stop_reason = None;
    let mut usage = None;
    writer.append(b"event: message_start\ndata: {\"message\":{")?;
    let first = writer.position();
    for member in members {
        let (key, value) = member?;
        writer.separator(first)?;
        match &root[key.clone()] {
            "\"content\"" => {
                content = Some(&root[value]);
                writer.append(br#""content":[]"#)?;
            }
            "\"stop_reason\"" => {
                stop_reason = Some(&root[value]);
                writer.append(br#""stop_reason":null"#)?;
            }
            "\"usage\"" => {
                usage = Some(&root[value.clone()]);
                writer.append(&root.as_bytes()[key.start..value.end])?;
            }
            _ => writer.append(&root.as_bytes()[key.start..value.end])?,
        }
    }
    for (missing, field) in [
        (content.is_none(), br#""content":[]"#.as_slice()),
        (stop_reason.is_none(), br#""stop_reason":null"#),
    ] {
        if missing {
            writer.separator(first)?;
            writer.append(field)?;
        }
    }
    writer.append(b"},\"type\":\"message_start\"}\n\n")?;

    if let Some(content) = content.filter(|content| content.starts_with('[')) {
        write_content_events(&mut writer, content)?;
    }
    writer.append(b"event: message_delta\ndata: {\"delta\":{\"stop_reason\":")?;
    writer.append(stop_reason.unwrap_or("\"end_turn\"").as_bytes())?;
    writer.append(br#","stop_sequence":null},"type":"message_delta","usage":{"output_tokens":"#)?;
    let output_tokens = usage
        .and_then(|usage| raw::last_member(usage, "output_tokens"))
        .unwrap_or("0");
    writer.append(output_tokens.as_bytes())?;
    writer.append(b"}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n")?;
    writer.finish(Ok(()))
}

fn write_content_events(writer: &mut JsonOutput, content: &str) -> Result<(), KernelError> {
    const START: &[u8] = b"event: content_block_start\ndata: ";
    const DELTA: &[u8] = b"event: content_block_delta\ndata: ";
    const STOP: &[u8] = b"event: content_block_stop\ndata: ";

    for (index, item) in raw::array_entries(content, 0)?.enumerate() {
        let [kind, text, call_id, name, input] =
            raw::last_members(item?, ["type", "text", "id", "name", "input"]);
        let index = index as u64;
        match kind {
            Some("\"text\"") => {
                writer.append(START)?;
                writer.append(br#"{"content_block":{"text":"","type":"text"},"index":"#)?;
                writer.unsigned(index)?;
                writer.append(b",\"type\":\"content_block_start\"}\n\n")?;
                if let Some(text) = text.filter(|text| text.starts_with('"') && *text != "\"\"") {
                    writer.append(DELTA)?;
                    writer.append(br#"{"delta":{"text":"#)?;
                    writer.append(text.as_bytes())?;
                    writer.append(br#","type":"text_delta"},"index":"#)?;
                    writer.unsigned(index)?;
                    writer.append(b",\"type\":\"content_block_delta\"}\n\n")?;
                }
            }
            Some("\"tool_use\"") => {
                let id = call_id
                    .filter(|value| value.starts_with('"'))
                    .unwrap_or("\"call_kiro\"");
                let name = name
                    .filter(|value| value.starts_with('"'))
                    .unwrap_or("\"tool_call\"");
                writer.append(START)?;
                writer.append(br#"{"content_block":{"id":"#)?;
                writer.append(id.as_bytes())?;
                writer.append(br#","input":{},"name":"#)?;
                writer.append(name.as_bytes())?;
                writer.append(br#","type":"tool_use"},"index":"#)?;
                writer.unsigned(index)?;
                writer.append(b",\"type\":\"content_block_start\"}\n\n")?;

                writer.append(DELTA)?;
                writer.append(br#"{"delta":{"partial_json":"#)?;
                writer.quoted(input.unwrap_or("{}"))?;
                writer.append(br#","type":"input_json_delta"},"index":"#)?;
                writer.unsigned(index)?;
                writer.append(b",\"type\":\"content_block_delta\"}\n\n")?;
            }
            _ => continue,
        }
        writer.append(STOP)?;
        writer.append(br#"{"index":"#)?;
        writer.unsigned(index)?;
        writer.append(b",\"type\":\"content_block_stop\"}\n\n")?;
    }
    Ok(())
}
