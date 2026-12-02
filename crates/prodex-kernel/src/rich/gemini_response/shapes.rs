use crate::KernelError;
use crate::json_scan::output::JsonOutput;

use super::{GeminiResponseKernelInput, GeminiResponseKernelOperation};

pub(super) fn write_text_source(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    output.append(br#"{"candidates":[{"content":{"parts":[{"text":"#)?;
    output.quoted(input.delta.unwrap_or_default())?;
    if input.operation == GeminiResponseKernelOperation::ReasoningSource {
        output.append(br#","thought":true"#)?;
    }
    output.append(b"}]}}]}")
}

pub(super) fn write_function_source(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    output.append(br#"{"candidates":[{"content":{"parts":[{"functionCall":{"id":"#)?;
    output.quoted(input.call_id.unwrap_or_default())?;
    output.append(br#","name":"#)?;
    output.quoted(input.name.unwrap_or_default())?;
    output.append(br#","args":"#)?;
    output.append(input.arguments.unwrap_or_default().as_bytes())?;
    output.append(b"}}]}}]}")
}

pub(super) fn write_output_text(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    output.append(br#"{"type":"output_text","text":"#)?;
    output.quoted(input.delta.unwrap_or_default())?;
    output.append(b"}")
}

pub(super) fn write_message_item(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    output.append(b"{")?;
    if input.operation == GeminiResponseKernelOperation::MessageItem {
        output.append(br#""id":"#)?;
        output.quoted(input.response_id.unwrap_or_default())?;
        output.append(b",")?;
    }
    output.append(br#""type":"message","role":"assistant","content":"#)?;
    output.append(input.content.unwrap_or_default().as_bytes())?;
    output.append(b"}")
}

pub(super) fn write_response_value(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    output.append(br#"{"id":"#)?;
    output.quoted(input.response_id.unwrap_or_default())?;
    output.append(br#","output":"#)?;
    output.append(input.output.unwrap_or_default().as_bytes())?;
    if let Some(model) = input.model {
        output.append(br#","model":"#)?;
        output.quoted(model)?;
    }
    for (field, fragment) in [
        (br#","usage":"#.as_slice(), input.usage),
        (br#","metadata":"#.as_slice(), input.metadata),
    ] {
        if let Some(fragment) = fragment {
            output.append(field)?;
            output.append(fragment.as_bytes())?;
        }
    }
    output.append(b"}")
}
