use std::collections::HashMap;

use super::super::super::gemini_request_json::decode_string_bytes;
use super::super::GEMINI_BRIDGE_REQUEST_MAX_BYTES;
use super::{
    JsonOutput, MessageText, Result, TextRequirement, member, message_text, string_body,
    string_has_non_space, write_message_text,
};
use crate::KernelError::InvalidInput;
use crate::json_scan::{raw::array_spans, skip_whitespace, strict::GEMINI_ARGUMENTS};

pub(super) type ToolNames<'a> = HashMap<&'a [u8], &'a [u8]>;

fn string_member<'a>(object: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    member(object, key).filter(|token| string_body(token).is_some())
}

pub(super) fn write_assistant<'a>(
    output: &mut JsonOutput,
    contents: usize,
    message: &'a [u8],
    names: &mut ToolNames<'a>,
) -> Result<()> {
    let checkpoint = output.position();
    output.field(contents, b"{\"role\":\"model\",\"parts\":[")?;
    let parts = output.position();
    write_message_text(
        output,
        parts,
        message_text(message),
        TextRequirement::Nonempty,
    )?;
    if let Some(calls) = member(message, b"tool_calls").filter(|calls| calls.starts_with(b"[")) {
        for call in array_spans(calls, 0)? {
            write_call(output, parts, &calls[call?], names)?;
        }
    }
    if output.position() == parts {
        output.truncate(checkpoint);
        Ok(())
    } else {
        output.append(b"]}")
    }
}

fn write_call<'a>(
    output: &mut JsonOutput,
    parts: usize,
    call: &'a [u8],
    names: &mut ToolNames<'a>,
) -> Result<()> {
    let Some(function) = member(call, b"function") else {
        return Ok(());
    };
    let id = string_member(call, b"id");
    let name = string_member(function, b"name");
    if let Some(id) = id.filter(|id| id.len() > 2) {
        if let Some(name) = name {
            names.insert(id, name);
        } else {
            names.remove(id);
        }
    }
    output.field(parts, b"{\"functionCall\":{\"name\":")?;
    output.append(name.unwrap_or(b"\"tool_call\""))?;
    output.append(b",\"args\":")?;
    write_arguments(output, member(function, b"arguments"))?;
    write_id(output, id)?;
    output.append(b"}}")
}

pub(super) fn write_response(
    output: &mut JsonOutput,
    parts: usize,
    message: &[u8],
    names: &ToolNames<'_>,
) -> Result<()> {
    let id = string_member(message, b"tool_call_id");
    let name = string_member(message, b"name").or_else(|| id.and_then(|id| names.get(id).copied()));
    output.field(parts, b"{\"functionResponse\":{\"name\":")?;
    output.append(name.unwrap_or(b"\"tool_call\""))?;
    output.append(b",\"response\":")?;
    write_response_value(output, message_text(message))?;
    write_id(output, id)?;
    output.append(b"}}")
}

fn write_id(output: &mut JsonOutput, id: Option<&[u8]>) -> Result<()> {
    if let Some(id) = id.filter(|id| string_has_non_space(id)) {
        output.append(b",\"id\":")?;
        output.append(id)?;
    }
    Ok(())
}

fn is_json(decoded: &[u8]) -> bool {
    decoded.len() <= GEMINI_BRIDGE_REQUEST_MAX_BYTES
        && GEMINI_ARGUMENTS
            .consume_value(decoded, 0)
            .is_some_and(|tail| skip_whitespace(tail).is_empty())
}

fn write_arguments(output: &mut JsonOutput, token: Option<&[u8]>) -> Result<()> {
    let checkpoint = output.position();
    if let Some(decoded) = token.and_then(decode_string_bytes)
        && output.append(&decoded).is_ok()
        && is_json(output.written_from(checkpoint))
    {
        return Ok(());
    }
    output.truncate(checkpoint);
    output.append(b"{}")
}

fn write_response_value(output: &mut JsonOutput, plan: Option<MessageText<'_>>) -> Result<()> {
    let checkpoint = output.position();
    if let Some(plan) = plan {
        let mut started = false;
        if plan
            .for_each_token(|token| {
                if started {
                    output.append(b"\n")?;
                }
                started = true;
                let decoded = decode_string_bytes(token).ok_or(InvalidInput)?;
                output.append(&decoded)
            })
            .is_err()
        {
            // A failed decoded response leaves the writer at the original field start.
            output.truncate(checkpoint);
            return Err(InvalidInput);
        }
        if is_json(output.written_from(checkpoint)) {
            return Ok(());
        }
        output.truncate(checkpoint);
    }
    output.append(b"{\"output\":\"")?;
    if let Some(plan) = plan {
        plan.write_inner(output)?;
    }
    output.append(b"\"}")
}
