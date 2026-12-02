use std::fmt::{self, Write};

use super::{
    KernelError, OpenAiCompatError, OpenAiCompatKernelOperation, OpenAiCompatStreamInput,
    OpenAiCompatStreamKind, bounded_input_size,
};
use crate::json::openai_compat_rtk::{insertion_offset, write_arguments};
use crate::json::tree::JsonOutput;

impl OpenAiCompatKernelOperation {
    /// Build a normalized response from caller-adapted JSON fragments.
    pub fn response(
        response_id: &str,
        created_at: u64,
        model: &str,
        output: &str,
        usage: Option<&str>,
    ) -> Result<Vec<u8>, OpenAiCompatError> {
        bounded_input_size([Some(response_id), Some(model), Some(output), usage])?;
        render(|writer| {
            writer.write_str(r#"{"id":"#)?;
            writer.quoted(response_id)?;
            write!(
                writer,
                r#","object":"response","created_at":{created_at},"model":"#
            )?;
            writer.quoted(model)?;
            write!(writer, r#","output":{output}"#)?;
            if let Some(usage) = usage {
                write!(writer, r#","usage":{usage}"#)?;
            }
            writer.write_char('}')
        })
    }

    /// Choose an event from adapted chat facts and preserve the existing frame.
    pub fn stream_event_from_chat(
        call_id: Option<&str>,
        name: Option<&str>,
        arguments: Option<&str>,
        text: Option<&str>,
        finished: bool,
    ) -> Result<Vec<u8>, OpenAiCompatError> {
        bounded_input_size([call_id, name, arguments, text])?;
        let (kind, delta) = if let Some(arguments) = arguments {
            (
                OpenAiCompatStreamKind::FunctionCallArgumentsDelta,
                Some(arguments),
            )
        } else if let Some(text) = text {
            (OpenAiCompatStreamKind::TextDelta, Some(text))
        } else if finished {
            (OpenAiCompatStreamKind::Done, None)
        } else {
            return Ok(Vec::new());
        };
        stream_event(OpenAiCompatStreamInput {
            kind,
            call_id,
            name,
            delta,
        })
    }
}

pub(super) fn render(
    write: impl FnOnce(&mut JsonOutput) -> fmt::Result,
) -> Result<Vec<u8>, OpenAiCompatError> {
    let mut output = JsonOutput::default();
    write(&mut output).map_err(|_| KernelError::Capacity)?;
    Ok(output.into_bytes())
}

fn stream_event(input: OpenAiCompatStreamInput<'_>) -> Result<Vec<u8>, OpenAiCompatError> {
    render(|writer| match input.kind {
        OpenAiCompatStreamKind::Done => writer.write_str("event: response.completed\ndata: {}\n\n"),
        OpenAiCompatStreamKind::TextDelta => {
            writer.write_str("event: response.output_text.delta\ndata: {\"delta\":")?;
            writer.quoted(input.delta.unwrap_or_default())?;
            writer.write_str(",\"type\":\"response.output_text.delta\"}\n\n")
        }
        OpenAiCompatStreamKind::FunctionCallArgumentsDelta => {
            writer.write_str("event: response.function_call_arguments.delta\ndata: {")?;
            if let Some(call_id) = input.call_id {
                writer.write_str(r#""call_id":"#)?;
                writer.quoted(call_id)?;
                writer.write_char(',')?;
            }
            writer.write_str(r#""delta":"#)?;
            write_arguments(
                writer,
                input.name.unwrap_or_default(),
                input.delta.unwrap_or_default(),
            )?;
            writer.write_str(",\"type\":\"response.function_call_arguments.delta\"}\n\n")
        }
    })
}

/// Build a normalized Responses SSE event.
pub fn openai_compat_stream_event(
    input: OpenAiCompatStreamInput<'_>,
) -> Result<Vec<u8>, OpenAiCompatError> {
    bounded_input_size([input.call_id, input.name, input.delta])?;
    stream_event(input)
}

/// Apply the chat-compatibility RTK argument rewrite to the original JSON text.
pub fn openai_compat_rtk_arguments(
    name: &str,
    arguments: &str,
) -> Result<String, OpenAiCompatError> {
    bounded_input_size([Some(name), Some(arguments)])?;
    let offset = insertion_offset(name, arguments);
    let mut output = String::new();
    output
        .try_reserve_exact(arguments.len() + 4 * usize::from(offset.is_some()))
        .map_err(|_| KernelError::Capacity)?;
    if let Some(offset) = offset {
        output.push_str(&arguments[..offset]);
        output.push_str("rtk ");
        output.push_str(&arguments[offset..]);
    } else {
        output.push_str(arguments);
    }
    Ok(output)
}
