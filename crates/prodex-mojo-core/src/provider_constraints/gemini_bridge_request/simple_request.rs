use std::borrow::Cow;

use super::super::gemini_request_json::member;
use super::{GeminiBridgeRequestKernelInput, builtin_tools::builtin_tool};
use crate::MojoError;
use crate::json_scan::{escaped_char, raw::array_spans, root_value_span};

pub(super) fn simple_request(
    input: GeminiBridgeRequestKernelInput<'_>,
) -> Result<Vec<u8>, MojoError> {
    let body = input.primary.ok_or(MojoError::InvalidInput)?;
    let result: &[u8] = if is_simple(body) { b"true" } else { b"false" };
    Ok(result.to_vec())
}

fn is_simple(body: &[u8]) -> bool {
    let Some(root) = root_value_span(body) else {
        return false;
    };
    let root = &body[root];
    if let Some(tools) = member(root, b"tools") {
        if !all_items(tools, |tool| builtin_tool(tool).unwrap_or(false)) {
            return false;
        }
        if member(root, b"tool_choice")
            .filter(|choice| is_string(choice))
            .is_some_and(|choice| !matches!(choice, b"\"auto\"" | b"\"none\""))
        {
            return false;
        }
    }
    member(root, b"input").is_some_and(|input| is_string(input) || all_items(input, message))
}

fn is_string(raw: &[u8]) -> bool {
    raw.starts_with(b"\"")
}

fn all_items(raw: &[u8], mut predicate: impl FnMut(&[u8]) -> bool) -> bool {
    array_spans(raw, 0)
        .is_ok_and(|mut spans| spans.all(|span| span.is_ok_and(|span| predicate(&raw[span]))))
}

fn content_item(item: &[u8]) -> bool {
    (member(item, b"text").is_some_and(is_string)
        || member(item, b"content").is_some_and(is_string))
        && member(item, b"type")
            .is_none_or(|kind| matches!(kind, b"\"input_text\"" | b"\"output_text\"" | b"\"text\""))
}

fn message(item: &[u8]) -> bool {
    if !item.starts_with(b"{")
        || member(item, b"type").is_some_and(|kind| kind != b"\"message\"")
        || member(item, b"content")
            .is_some_and(|content| !is_string(content) && !all_items(content, content_item))
        || member(item, b"gemini_native_parts").is_some()
    {
        return false;
    }
    let tool_calls = member(item, b"tool_calls");
    match member(item, b"role").filter(|role| is_string(role)) {
        None | Some(b"\"system\"" | b"\"user\"") => tool_calls.is_none(),
        Some(b"\"assistant\"") => tool_calls.is_none_or(|calls| all_items(calls, tool_call)),
        Some(b"\"tool\"") => {
            member(item, b"tool_call_id").is_none_or(is_string)
                && member(item, b"name").is_none_or(is_string)
        }
        Some(_) => false,
    }
}

fn tool_call(call: &[u8]) -> bool {
    if member(call, b"id").is_some_and(|id| !is_string(id)) {
        return false;
    }
    let Some(function) = member(call, b"function") else {
        return false;
    };
    member(function, b"name").is_some_and(is_string)
        && member(function, b"arguments")
            .and_then(decode_string_bytes)
            .is_some_and(|arguments| root_value_span(&arguments).is_some())
}

// Decode escapes strictly and retain literal bytes for the structural scan.
fn decode_string_bytes(raw: &[u8]) -> Option<Cow<'_, [u8]>> {
    let raw = raw.strip_prefix(b"\"")?.strip_suffix(b"\"")?;
    if !raw.contains(&b'\\') {
        return Some(Cow::Borrowed(raw));
    }

    let mut decoded = Vec::with_capacity(raw.len());
    let mut remaining = raw;
    while let Some(escape) = remaining.iter().position(|&byte| byte == b'\\') {
        decoded.extend_from_slice(&remaining[..escape]);
        let (character, tail) = escaped_char(&remaining[escape + 1..])?;
        decoded.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
        remaining = tail;
    }
    decoded.extend_from_slice(remaining);
    Some(Cow::Owned(decoded))
}
