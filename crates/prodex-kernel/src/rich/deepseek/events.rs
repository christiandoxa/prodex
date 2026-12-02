use crate::{KernelError, json_scan::output::JsonOutput};

use super::{DeepSeekKernelInput, DeepSeekKernelOperation};

fn write_prefix(
    output: &mut JsonOutput,
    kind: &str,
    sequence: u64,
    created_at: Option<u64>,
) -> Result<(), KernelError> {
    output.append(br#"{"type":"#)?;
    output.quoted(kind)?;
    output.append(br#","sequence_number":"#)?;
    output.unsigned(sequence)?;
    if let Some(created_at) = created_at {
        output.append(br#","created_at":"#)?;
        output.unsigned(created_at)?;
    }
    Ok(())
}

pub(super) fn write_created(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    write_prefix(
        output,
        "response.created",
        input.sequence_number,
        Some(input.created_at),
    )?;
    output.append(br#","response":{"id":"#)?;
    output.quoted(input.response_id.unwrap_or_default())?;
    output.append(b"}}")
}

pub(super) fn write_completed(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    write_prefix(
        output,
        "response.completed",
        input.sequence_number,
        Some(input.created_at),
    )?;
    output.append(br#","response":"#)?;
    output.append(input.response.unwrap_or_default().as_bytes())?;
    output.append(b"}")
}

pub(super) fn write_output_item(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    let kind = match input.operation {
        DeepSeekKernelOperation::OutputItemAddedEvent => "response.output_item.added",
        DeepSeekKernelOperation::OutputItemDoneEvent => "response.output_item.done",
        _ => return Err(KernelError::InvalidInput),
    };
    write_prefix(output, kind, input.sequence_number, None)?;
    output.append(br#","item":"#)?;
    output.append(input.item.unwrap_or_default().as_bytes())?;
    output.append(b"}")
}

pub(super) fn write_call_delta(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    write_prefix(
        output,
        "response.function_call_arguments.delta",
        input.sequence_number,
        None,
    )?;
    output.append(br#","call_id":"#)?;
    output.quoted(input.call_id.unwrap_or_default())?;
    output.append(br#","delta":"#)?;
    output.quoted(input.delta.unwrap_or_default())?;
    output.append(b"}")
}

pub(super) fn write_text_delta(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    write_prefix(
        output,
        "response.output_text.delta",
        input.sequence_number,
        Some(input.created_at),
    )?;
    output.append(br#","response_id":"#)?;
    output.quoted(input.response_id.unwrap_or_default())?;
    output.append(br#","delta":"#)?;
    output.quoted(input.delta.unwrap_or_default())?;
    output.append(b"}")
}

pub(super) fn write_delta_source(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    match input.operation {
        DeepSeekKernelOperation::FunctionCallArgumentsDeltaSource => {
            output.append(br#"{"choices":[{"delta":{"tool_calls":[{"id":"#)?;
            output.quoted(input.call_id.unwrap_or_default())?;
            output.append(br#","function":{"arguments":"#)?;
            output.quoted(input.arguments.unwrap_or_default())?;
            output.append(b"}}]}}]}")
        }
        DeepSeekKernelOperation::TextDeltaSource => {
            output.append(br#"{"choices":[{"delta":{"content":"#)?;
            output.quoted(input.delta.unwrap_or_default())?;
            output.append(b"}}]}")
        }
        _ => Err(KernelError::InvalidInput),
    }
}

#[cfg(test)]
mod tests {
    use super::super::deepseek_kernel;
    use super::*;

    #[test]
    fn stream_events_preserve_integer_order_raw_items_and_escape_bytes() {
        let mut completed =
            DeepSeekKernelInput::new(DeepSeekKernelOperation::ResponseCompletedEvent);
        completed.sequence_number = u64::MAX;
        completed.created_at = 0;
        completed.response = Some(r#"{ "id": "\u0041" }"#);
        assert_eq!(
            deepseek_kernel(completed).unwrap(),
            br#"{"type":"response.completed","sequence_number":18446744073709551615,"created_at":0,"response":{ "id": "\u0041" }}"#,
        );

        let mut item = DeepSeekKernelInput::new(DeepSeekKernelOperation::OutputItemDoneEvent);
        item.sequence_number = 12;
        item.created_at = u64::MAX;
        item.item = Some(r#"{"a": 0.001E+2}"#);
        assert_eq!(
            deepseek_kernel(item).unwrap(),
            br#"{"type":"response.output_item.done","sequence_number":12,"item":{"a": 0.001E+2}}"#,
        );

        let mut delta =
            DeepSeekKernelInput::new(DeepSeekKernelOperation::FunctionCallArgumentsDeltaSource);
        delta.call_id = Some("call-\u{0000}");
        delta.arguments = Some(r#"{ "x": "\u0041" }"#);
        assert_eq!(
            deepseek_kernel(delta).unwrap(),
            br#"{"choices":[{"delta":{"tool_calls":[{"id":"call-\u0000","function":{"arguments":"{ \"x\": \"\\u0041\" }"}}]}}]}"#,
        );
    }
}
