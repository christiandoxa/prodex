use crate::KernelError;
use crate::json_scan::output::JsonOutput;

use super::{GeminiResponseKernelInput, GeminiResponseKernelOperation};

fn event_prefix(
    output: &mut JsonOutput,
    event: &str,
    sequence_number: u64,
    created_at: Option<u64>,
) -> Result<(), KernelError> {
    output.append(br#"{"type":""#)?;
    output.append(event.as_bytes())?;
    output.append(br#"","sequence_number":"#)?;
    output.unsigned(sequence_number)?;
    if let Some(created_at) = created_at {
        output.append(br#","created_at":"#)?;
        output.unsigned(created_at)?;
    }
    Ok(())
}

fn string_field(
    output: &mut JsonOutput,
    key: &[u8],
    value: Option<&str>,
) -> Result<(), KernelError> {
    output.append(key)?;
    output.quoted(value.unwrap_or_default())
}

pub(super) fn write_lifecycle(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    use GeminiResponseKernelOperation::*;

    let sequence = input.sequence_number;
    let created_at = Some(input.created_at);
    match input.operation {
        ResponseCreated => {
            event_prefix(output, "response.created", sequence, created_at)?;
            string_field(output, br#","response":{"id":"#, input.response_id)?;
            output.append(b"}")
        }
        ResponseCompleted => {
            event_prefix(output, "response.completed", sequence, created_at)?;
            output.append(br#","response":"#)?;
            output.append(input.response.unwrap_or_default().as_bytes())
        }
        ResponseIncomplete => {
            event_prefix(output, "response.incomplete", sequence, created_at)?;
            string_field(output, br#","response":{"id":"#, input.response_id)?;
            string_field(
                output,
                br#","status":"incomplete","incomplete_details":{"reason":"#,
                input.reason,
            )?;
            string_field(output, br#","message":"#, input.message)?;
            output.append(b"}}")
        }
        ResponseMetadata => {
            event_prefix(output, "response.metadata", sequence, created_at)?;
            string_field(output, br#","response_id":"#, input.response_id)?;
            output.append(br#","metadata":"#)?;
            output.append(input.metadata.unwrap_or_default().as_bytes())
        }
        _ => return Err(KernelError::InvalidInput),
    }?;
    output.append(b"}")
}

pub(super) fn write_item(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    let done = input.operation == GeminiResponseKernelOperation::OutputItemDone;
    let event = if done {
        "response.output_item.done"
    } else {
        "response.output_item.added"
    };
    event_prefix(output, event, input.sequence_number, None)?;
    output.append(br#","item":"#)?;
    output.append(input.item.unwrap_or_default().as_bytes())?;
    if done && input.response_id.is_some() {
        string_field(output, br#","response_id":"#, input.response_id)?;
    }
    output.append(b"}")
}

pub(super) fn write_call_arguments_delta(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    event_prefix(
        output,
        "response.function_call_arguments.delta",
        input.sequence_number,
        None,
    )?;
    if input.call_id.is_some() {
        string_field(output, br#","call_id":"#, input.call_id)?;
    }
    string_field(output, br#","delta":"#, input.delta)?;
    if input.signature.is_some() {
        string_field(output, br#","thought_signature":"#, input.signature)?;
    }
    output.append(b"}")
}

pub(super) fn write_text_delta(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    event_prefix(
        output,
        "response.output_text.delta",
        input.sequence_number,
        Some(input.created_at),
    )?;
    string_field(output, br#","response_id":"#, input.response_id)?;
    string_field(output, br#","delta":"#, input.delta)?;
    output.append(b"}")
}

pub(super) fn write_reasoning(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    let delta = input.operation == GeminiResponseKernelOperation::ReasoningSummaryTextDelta;
    let event = if delta {
        "response.reasoning_summary_text.delta"
    } else {
        "response.reasoning_summary_part.added"
    };
    event_prefix(output, event, input.sequence_number, None)?;
    string_field(output, br#","response_id":"#, input.response_id)?;
    output.append(br#","summary_index":"#)?;
    output.unsigned(input.summary_index)?;
    if delta {
        string_field(output, br#","delta":"#, input.delta)?;
    }
    output.append(b"}")
}
