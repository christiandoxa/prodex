use std::borrow::Cow;

use super::{
    KIRO_KERNEL_MAX_BYTES, KIRO_RESPONSE_MAX_BYTES, KIRO_RESPONSE_MAX_OUTPUT_BYTES, MojoError,
};
use crate::json_scan::{escaped_char, output::JsonOutput, raw, root_value_span};

/// Rewrites a Kiro Responses document into an Anthropic message.
pub fn kiro_rewrite_anthropic_response_json(
    input: &str,
    requested_model: &str,
) -> Result<Vec<u8>, MojoError> {
    if input.len() > KIRO_RESPONSE_MAX_BYTES || requested_model.len() > KIRO_KERNEL_MAX_BYTES {
        return Err(MojoError::InvalidInput);
    }
    let root = &input[root_value_span(input.as_bytes()).ok_or(MojoError::InvalidInput)?];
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

fn decode_arguments(raw: &str) -> Result<Cow<'_, str>, MojoError> {
    let Some((prefix, escape)) = raw.split_once('\\') else {
        return Ok(Cow::Borrowed(raw));
    };
    let mut result = String::with_capacity(raw.len());
    result.push_str(prefix);
    let mut tail = escape;
    loop {
        let (ch, rest) = escaped_char(tail.as_bytes()).ok_or(MojoError::InvalidInput)?;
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
    write: &mut impl FnMut(&str) -> Result<(), MojoError>,
) -> Result<(), MojoError> {
    if depth > 128 {
        return Err(MojoError::InvalidInput);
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
