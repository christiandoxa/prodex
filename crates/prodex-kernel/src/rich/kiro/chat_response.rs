use super::{
    KIRO_RESPONSE_MAX_BYTES, KIRO_RESPONSE_MAX_OUTPUT_BYTES, KernelError, KiroChatResponseInputPlan,
};
use crate::json_scan::{output::JsonOutput, raw, root_value_span};

/// Rewrites a Kiro Responses document into Chat Completions JSON.
pub fn kiro_rewrite_chat_response_json(
    input: &str,
    request_id: u64,
) -> Result<Vec<u8>, KernelError> {
    if input.len() > KIRO_RESPONSE_MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let root = &input[root_value_span(input.as_bytes()).ok_or(KernelError::InvalidInput)?];
    let [
        id,
        created,
        model,
        output,
        metadata,
        status,
        error,
        requested_model,
        incomplete,
    ] = raw::last_members(
        root,
        [
            "id",
            "created_at",
            "model",
            "output",
            "metadata",
            "status",
            "error",
            "requested_model",
            "incomplete_details",
        ],
    );
    let output = output
        .filter(|output| output.starts_with('['))
        .unwrap_or("[]");
    let (assistant_text, has_tools) = message_text_and_tools(output)?;
    let reasoning = metadata
        .and_then(|metadata| raw::last_member(metadata, "kiro"))
        .and_then(|kiro| raw::last_member(kiro, "reasoning_content"))
        .and_then(string_token)
        .filter(|text| *text != "\"\"");
    let refusal = error
        .filter(|_| status == Some("\"failed\""))
        .map(|error| raw::last_member(error, "message").unwrap_or("\"Kiro request failed\""));
    let finish = if has_tools {
        "tool_calls"
    } else if incomplete.and_then(|details| raw::last_member(details, "reason"))
        == Some("\"max_output_tokens\"")
    {
        "length"
    } else {
        "stop"
    };

    let mut writer = JsonOutput::new(KIRO_RESPONSE_MAX_OUTPUT_BYTES);
    writer.append(br#"{"id":"chatcmpl_"#)?;
    if let Some(id) = id.and_then(raw::string_body) {
        writer.append(id.as_bytes())?;
    } else {
        writer.append(b"kiro_")?;
        writer.unsigned(request_id)?;
    }
    writer.append(br#"","object":"chat.completion","created":"#)?;
    let created = created
        .filter(|value| value.bytes().all(|byte| byte.is_ascii_digit()))
        .unwrap_or("0");
    writer.append(created.as_bytes())?;
    writer.append(br#","model":"#)?;
    writer.append(
        model
            .and_then(string_token)
            .unwrap_or("\"kiro-cli\"")
            .as_bytes(),
    )?;
    writer.append(br#","choices":[{"index":0,"message":{"role":"assistant","content":"#)?;
    let text = assistant_text
        .filter(|text| *text != "\"\"")
        .unwrap_or(if has_tools { "null" } else { "\"\"" });
    writer.append(text.as_bytes())?;
    if has_tools {
        writer.append(br#","tool_calls":["#)?;
        write_tool_calls(&mut writer, output)?;
        writer.append(b"]")?;
    }
    for (key, value) in [
        (br#","reasoning_content":"#.as_slice(), reasoning),
        (br#","refusal":"#, refusal),
    ] {
        if let Some(value) = value {
            writer.append(key)?;
            writer.append(value.as_bytes())?;
        }
    }
    writer.append(br#"},"finish_reason":""#)?;
    writer.append(finish.as_bytes())?;
    writer.append(br#""}]"#)?;
    for (key, value) in [
        (br#","requested_model":"#.as_slice(), requested_model),
        (br#","metadata":"#, metadata),
    ] {
        if let Some(value) = value {
            writer.append(key)?;
            writer.append(value.as_bytes())?;
        }
    }
    writer.append(b"}")?;
    writer.finish(Ok(()))
}

fn string_token(value: &str) -> Option<&str> {
    value.starts_with('"').then_some(value)
}

fn message_text_and_tools(output: &str) -> Result<(Option<&str>, bool), KernelError> {
    let mut message_seen = false;
    let mut assistant_text = None;
    let mut has_tools = false;
    for item in raw::array_entries(output, 0)? {
        let item = item?;
        match raw::last_member(item, "type") {
            Some("\"message\"") if !message_seen => {
                message_seen = true;
                assistant_text = raw::last_member(item, "content")
                    .and_then(|content| raw::array_entries(content, 0).ok())
                    .and_then(|mut entries| entries.next()?.ok())
                    .and_then(|part| raw::last_member(part, "text"))
                    .and_then(string_token);
            }
            Some("\"function_call\"") => has_tools = true,
            _ => {}
        }
        if message_seen && has_tools {
            break;
        }
    }
    Ok((assistant_text, has_tools))
}

fn write_tool_calls(writer: &mut JsonOutput, output: &str) -> Result<(), KernelError> {
    let start = writer.position();
    for item in raw::array_entries(output, 0)? {
        let [kind, call_id, name, arguments] =
            raw::last_members(item?, ["type", "call_id", "name", "arguments"]);
        if kind != Some("\"function_call\"") {
            continue;
        }
        writer.separator(start)?;
        writer.append(br#"{"id":"#)?;
        writer.append(
            call_id
                .and_then(string_token)
                .unwrap_or("\"call_kiro\"")
                .as_bytes(),
        )?;
        writer.append(br#","type":"function","function":{"name":"#)?;
        writer.append(
            name.and_then(string_token)
                .unwrap_or("\"tool_call\"")
                .as_bytes(),
        )?;
        writer.append(br#","arguments":"#)?;
        writer.append(
            arguments
                .and_then(string_token)
                .unwrap_or("\"{}\"")
                .as_bytes(),
        )?;
        writer.append(b"}}")?;
    }
    Ok(())
}

pub fn kiro_chat_response_input_plan(input: &[u8]) -> KiroChatResponseInputPlan {
    use KiroChatResponseInputPlan as Plan;

    if input.len() > KIRO_RESPONSE_MAX_BYTES {
        return Plan::TooLarge;
    }
    if std::str::from_utf8(input).is_err() {
        return Plan::InvalidJson;
    }
    match crate::json_scan::root_value_span(input) {
        Some(span) if input[span.start] == b'{' => Plan::Valid,
        Some(_) => Plan::InvalidResponseBody,
        None => Plan::InvalidJson,
    }
}
