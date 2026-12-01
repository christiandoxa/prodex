use crate::MojoError;
use crate::json_scan::output::JsonOutput;

use super::{GeminiResponseKernelInput, status};

fn append_array_items(output: &mut JsonOutput, array: &str) -> Result<(), MojoError> {
    let items = array
        .strip_prefix('[')
        .and_then(|array| array.strip_suffix(']'))
        .ok_or(MojoError::InvalidInput)?;
    output.append(items.as_bytes())
}

pub(super) fn write_message(
    output: &mut JsonOutput,
    text: Option<&str>,
    content: &str,
) -> Result<(), MojoError> {
    output.append(br#"{"type":"message","role":"assistant","content":["#)?;
    let start = output.position();
    if let Some(text) = text {
        output.append(br#"{"type":"output_text","text":"#)?;
        output.quoted(text)?;
        output.append(b"}")?;
    }
    if !content.is_empty() {
        output.separator(start)?;
        append_array_items(output, content)?;
    }
    output.append(b"]}")
}

pub(super) fn write_stream_assistant(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    let arguments = input.arguments.unwrap_or_default();
    output.append(br#"{"role":"assistant","content":"#)?;
    if let Some(text) = input.delta.filter(|text| !text.is_empty()) {
        output.quoted(text)?;
    } else if arguments.is_empty() {
        output.append(b"null")?;
    } else {
        output.append(br#""""#)?;
    }
    if let Some(reason) = input.reason.filter(|reason| !reason.is_empty()) {
        output.append(br#","reasoning_content":"#)?;
        output.quoted(reason)?;
    }
    for (field, fragment) in [
        (br#","gemini_media_content":"#.as_slice(), input.content),
        (br#","gemini_native_parts":"#.as_slice(), input.item),
        (br#","gemini_image_generation":"#.as_slice(), input.output),
        (br#","gemini_metadata":"#.as_slice(), input.metadata),
        (br#","tool_calls":"#.as_slice(), input.arguments),
    ] {
        if let Some(fragment) = fragment.filter(|fragment| !fragment.is_empty()) {
            output.append(field)?;
            output.append(fragment.as_bytes())?;
        }
    }
    output.append(b"}")
}

pub(super) fn write_stream_output_items(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    output.append(b"[")?;
    let start = output.position();
    if let Some(response) = input.response {
        output.append(response.as_bytes())?;
    }
    if let Some(items) = input.output.filter(|items| items.len() > 2) {
        output.separator(start)?;
        append_array_items(output, items)?;
    }
    let text = input.delta.filter(|text| !text.is_empty());
    let content = input.content.unwrap_or_default();
    if text.is_some() || !content.is_empty() {
        output.separator(start)?;
        write_message(output, text, content)?;
    }
    if input.reason_present {
        output.separator(start)?;
        write_message(output, Some(input.reason.unwrap_or_default()), "")?;
    }
    if let Some(arguments) = input.arguments.filter(|arguments| arguments.len() > 2) {
        output.separator(start)?;
        append_array_items(output, arguments)?;
    }
    output.append(b"]")
}

fn write_failure(
    output: &mut JsonOutput,
    code: &str,
    prefix: &str,
    reason: &str,
) -> Result<(), MojoError> {
    output.append(br#","status":"failed","error":{"code":""#)?;
    output.append(code.as_bytes())?;
    output.append(br#"","message":""#)?;
    output.append(prefix.as_bytes())?;
    output.escaped(reason)?;
    output.append(br#""}"#)
}

fn write_buffered_status(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
    has_visible_output: bool,
) -> Result<(), MojoError> {
    let message = input.message.unwrap_or_default();
    if !message.trim().is_empty() {
        return write_failure(
            output,
            "gemini_prompt_blocked",
            "Gemini blocked the prompt: ",
            message,
        );
    }
    let reason = input.reason.unwrap_or_default();
    if reason == "MAX_TOKENS" {
        return output.append(br#","status":"incomplete","incomplete_details":{"reason":"max_output_tokens","message":"Gemini stopped because it reached the maximum output token limit."}"#);
    }
    if let Some(code) = status::finish_failure_code(reason) {
        return write_failure(
            output,
            code,
            "Gemini ended the stream with finishReason=",
            reason,
        );
    }
    if has_visible_output {
        return Ok(());
    }
    let prefix = "Gemini returned no visible response content.";
    if reason.trim().is_empty() {
        write_failure(output, "gemini_empty_response", prefix, "")
    } else {
        write_failure(
            output,
            "gemini_empty_response",
            "Gemini returned no visible response content. finishReason=",
            reason,
        )
    }
}

pub(super) fn write_buffered(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    let suppress_text = input.reason_present
        && input
            .response
            .is_some_and(|flags| flags.as_bytes().contains(&b'1'));
    let text = input
        .delta
        .filter(|text| !suppress_text && !text.is_empty());
    let content = input.content.unwrap_or_default();
    let response_items = input.output.unwrap_or_default();
    let citations = input.citations.filter(|citations| !citations.is_empty());

    output.append(br#"{"id":"#)?;
    output.quoted(input.response_id.unwrap_or_default())?;
    output.append(br#","object":"response","model":"#)?;
    output.quoted(input.model.unwrap_or_default())?;
    output.append(br#","output":["#)?;
    let start = output.position();
    if text.is_some() || !content.is_empty() {
        write_message(output, text, content)?;
        if response_items.len() > 2 {
            output.append(b",")?;
        }
    }
    append_array_items(output, response_items)?;
    if let Some(citations) = citations {
        output.separator(start)?;
        write_message(output, Some(citations), "")?;
    }
    output.append(b"]")?;
    if input.created_at_present {
        output.append(br#","created_at":"#)?;
        output.unsigned(input.created_at)?;
    }
    for (field, fragment, allow_empty) in [
        (
            br#","usage":"#.as_slice(),
            input.usage,
            input.include_empty_usage,
        ),
        (
            br#","metadata":"#.as_slice(),
            input.metadata,
            input.include_empty_metadata,
        ),
    ] {
        if let Some(fragment) = fragment
            .filter(|fragment| !fragment.is_empty())
            .or(allow_empty.then_some("{}"))
        {
            output.append(field)?;
            output.append(fragment.as_bytes())?;
        }
    }
    let has_visible_output =
        text.is_some() || content.len() > 2 || response_items.len() > 2 || citations.is_some();
    write_buffered_status(output, input, has_visible_output)?;
    output.append(b"}")
}
