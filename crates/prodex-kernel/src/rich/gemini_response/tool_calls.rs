use crate::KernelError;
use crate::json::chat_tool_names::split_gemini_namespace;
use crate::json_scan::{
    output::JsonOutput,
    raw::{last_members, nonblank_string, string_body},
};
use crate::rich::response_items::{
    FunctionCallItem, write_custom_tool_call, write_message, write_tool_search_call,
};

use super::{GeminiResponseKernelInput, GeminiResponseKernelOperation, payload, stream_ids};

pub(super) fn is_special_tool(name: Option<&str>) -> bool {
    matches!(name, Some("tool_search" | "apply_patch"))
}

pub(super) fn write_added(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    if is_special_tool(input.name) {
        return output.append(b"null");
    }
    write_response_function(output, input)
}

pub(super) fn write_completed(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    if input.reason_present {
        return write_message(output, Some(input.message.unwrap_or_default()), "");
    }
    let call_id = input.call_id.unwrap_or_default();
    match input.name.filter(|_| input.created_at_present) {
        Some("tool_search") => {
            write_tool_search_call(output, call_id, input.arguments.unwrap_or_default())
        }
        Some("apply_patch") => write_custom_tool_call(
            output,
            call_id,
            "apply_patch",
            input.response.unwrap_or_default(),
        ),
        _ => write_response_function(output, input),
    }
}

fn write_response_function(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    let name = input.name.unwrap_or_default();
    let (namespace, local) = if let Some(namespace) = input.namespace {
        (Some(namespace), name)
    } else if let Some((namespace, local)) = split_gemini_namespace(name) {
        (Some(namespace), local)
    } else {
        (None, name)
    };

    FunctionCallItem {
        call_id: input.call_id.unwrap_or_default(),
        name: local,
        arguments: (input.operation == GeminiResponseKernelOperation::StreamCompletedToolCallItem)
            .then_some(input.arguments.unwrap_or_default()),
        namespace,
        signature: input.signature,
    }
    .write(output)
}

pub(super) fn write_chat_call(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    output.append(br#"{"id":"#)?;
    output.quoted(input.call_id.unwrap_or_default())?;
    output.append(br#","type":"function","function":{"name":"#)?;
    output.quoted(input.name.unwrap_or_default())?;
    output.append(br#","arguments":"#)?;
    output.quoted(input.arguments.unwrap_or_default())?;
    output.append(b"}")?;
    if let Some(signature) = input.signature {
        output.append(br#","gemini_thought_signature":"#)?;
        output.quoted(signature)?;
    }
    output.append(b"}")
}

pub(super) fn write_stream_call(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    output.append(br#"{"call_id":"#)?;
    if let Some(call_id) = input.call_id {
        output.quoted(call_id)?;
    } else {
        stream_ids::write_tool_call_id(output, input.sequence_number, input.summary_index)?;
    }
    let name = if input.reason_present {
        input.name.unwrap_or_default()
    } else {
        "tool_call"
    };
    output.append(br#","name":"#)?;
    output.quoted(name)?;
    output.append(br#","arguments":"#)?;
    output.quoted(input.arguments.unwrap_or_default())?;
    if let Some(signature) = input.signature {
        output.append(br#","thought_signature":"#)?;
        output.quoted(signature)?;
    }
    output.append(b"}")
}

pub(super) fn write_function_delta(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    let root = payload::root_object(input.response.unwrap_or_default())
        .ok_or(KernelError::InvalidInput)?;
    let [name, arguments, call_id] = last_members(root, ["name", "args", "id"]);
    output.append(b"{")?;
    if let Some(call_id) = call_id.filter(|call_id| nonblank_string(call_id)) {
        output.append(br#""explicit_call_id":"#)?;
        output.append(call_id.as_bytes())?;
        output.append(b",")?;
    }
    let name = name
        .filter(|name| string_body(name).is_some())
        .unwrap_or(r#""tool_call""#);
    output.append(br#""name":"#)?;
    output.append(name.as_bytes())?;
    output.append(br#","arguments":"#)?;
    output.quoted(arguments.unwrap_or("{}"))?;
    output.append(b"}")
}
