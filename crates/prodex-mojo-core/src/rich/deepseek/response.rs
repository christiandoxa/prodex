use crate::{MojoError, json_scan::output::JsonOutput};

use super::{super::response_message, DeepSeekKernelInput};

fn write_usage_metadata(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    for (key, value) in [
        (br#","usage":"#.as_slice(), input.usage),
        (br#","metadata":"#.as_slice(), input.metadata),
    ] {
        if let Some(value) = value {
            output.append(key)?;
            output.append(value.as_bytes())?;
        }
    }
    Ok(())
}

pub(super) fn write_stream_response(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    output.append(br#"{"id":"#)?;
    output.quoted(input.response_id.unwrap_or_default())?;
    output.append(br#","output":"#)?;
    output.append(input.output.unwrap_or_default().as_bytes())?;
    if let Some(model) = input.model {
        output.append(br#","model":"#)?;
        output.quoted(model)?;
    }
    write_usage_metadata(output, input)?;
    output.append(b"}")
}

pub(super) fn write_buffered_response(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    output.append(br#"{"id":"#)?;
    output.quoted(input.response_id.unwrap_or_default())?;
    output.append(br#","object":"response","created_at":"#)?;
    output.unsigned(input.created_at)?;
    output.append(br#","model":"#)?;
    output.quoted(input.model.unwrap_or_default())?;
    output.append(br#","output":"#)?;
    output.append(input.output.unwrap_or_default().as_bytes())?;
    if input.error_code.is_some() || input.error_message.is_some() {
        output.append(br#","status":"failed","error":{"code":"#)?;
        output.quoted(input.error_code.unwrap_or_default())?;
        output.append(br#","message":"#)?;
        output.quoted(input.error_message.unwrap_or_default())?;
        output.append(b"}")?;
    }
    write_usage_metadata(output, input)?;
    output.append(b"}")
}

pub(super) fn write_chat_assistant(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    output.append(br#"{"role":"assistant","content":"#)?;
    if let Some(content) = input.content {
        output.quoted(content)?;
    } else if input.tool_calls.is_some() {
        output.append(br#""""#)?;
    } else {
        output.append(b"null")?;
    }
    if let Some(reasoning) = input.reasoning_content {
        output.append(br#","reasoning_content":"#)?;
        output.quoted(reasoning)?;
    }
    if let Some(tool_calls) = input.tool_calls {
        output.append(br#","tool_calls":"#)?;
        output.append(tool_calls.as_bytes())?;
    }
    output.append(b"}")
}

pub(super) fn write_output_text(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    response_message::write_message(output, Some(input.delta.unwrap_or_default()), "")
}

#[cfg(test)]
mod tests {
    use super::super::{DEEPSEEK_KERNEL_MAX_BYTES, DeepSeekKernelOperation, deepseek_kernel};
    use super::*;
    use crate::MojoIssue;

    #[test]
    fn buffered_response_keeps_error_order_and_only_output_uses_large_view_limit() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::BufferedResponse);
        input.created_at = u64::MAX;
        input.response_id = Some("resp");
        input.output = Some(" [1] ");
        input.error_message = Some("fixture");
        input.usage = Some("null");
        input.metadata = Some("{}");
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"id":"resp","object":"response","created_at":18446744073709551615,"model":"","output": [1] ,"status":"failed","error":{"code":"","message":"fixture"},"usage":null,"metadata":{}}"#,
        );

        let extra = "x".repeat(DEEPSEEK_KERNEL_MAX_BYTES + 1);
        input.extra = Some(&extra);
        assert_eq!(
            deepseek_kernel(input),
            Err(MojoError::Structured(MojoIssue {
                domain: 8,
                kind: 1,
                field: 0,
                object_index: -1,
                byte_offset: 0,
                byte_length: 1,
                expected: 0,
            })),
        );
    }
}
