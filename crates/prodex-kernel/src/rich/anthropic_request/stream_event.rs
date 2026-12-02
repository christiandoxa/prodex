use crate::KernelError;
use crate::json_scan::output::JsonOutput;

use super::{AnthropicRequestKernelInput, envelope, raw, web_search};

pub(super) fn write(
    output: &mut JsonOutput,
    input: AnthropicRequestKernelInput<'_>,
) -> Result<(), KernelError> {
    let source = input.content.unwrap_or_default();
    match raw::field(source, r#""type""#) {
        Some(r#""message_start""#) => {
            let message = raw::field(source, r#""message""#).unwrap_or_default();
            start(output, b"response.created")?;
            output.append(br#","response":"#)?;
            envelope::write_start(
                output,
                raw::field(message, r#""id""#),
                raw::field(message, r#""model""#),
                input.created_at,
                "[]",
            )?;
            output.append(b"}}\n\n")
        }
        Some(r#""content_block_start""#) => {
            let Some(block) = raw::field(source, r#""content_block""#) else {
                return reject(
                    output,
                    b"Anthropic content_block_start requires content_block",
                );
            };
            write_block(output, source, block)
        }
        Some(r#""content_block_delta""#) => write_delta(output, source),
        Some(r#""message_stop""#) => {
            start(output, b"response.completed")?;
            output.append(b"}\n\n")
        }
        Some(r#""error""#) => {
            start(output, b"error")?;
            output.append(br#","error":"#)?;
            output.append(
                raw::field(source, r#""error""#)
                    .unwrap_or("null")
                    .as_bytes(),
            )?;
            output.append(b"}\n\n")
        }
        _ => output.append(&[0]),
    }
}

fn start(output: &mut JsonOutput, event: &[u8]) -> Result<(), KernelError> {
    output.append(b"\x01event: ")?;
    output.append(event)?;
    output.append(b"\ndata: {\"type\":\"")?;
    output.append(event)?;
    output.append(b"\"")
}

fn reject(output: &mut JsonOutput, reason: &[u8]) -> Result<(), KernelError> {
    output.append(&[2])?;
    output.append(reason)
}

fn write_index(output: &mut JsonOutput, event: &[u8], source: &str) -> Result<(), KernelError> {
    start(output, event)?;
    output.append(br#","output_index":"#)?;
    output.append(raw::field(source, r#""index""#).unwrap_or("0").as_bytes())
}

fn write_block(output: &mut JsonOutput, source: &str, block: &str) -> Result<(), KernelError> {
    let Some(kind) = raw::field(block, r#""type""#) else {
        return reject(output, b"Anthropic content block requires type");
    };
    let added = b"response.output_item.added";
    match kind {
        r#""text""# => {
            write_index(output, added, source)?;
            output.append(br#","item":{"type":"message","role":"assistant","content":[]}"#)?;
        }
        r#""tool_use""# => {
            write_index(output, added, source)?;
            output.append(br#","item":{"type":"function_call","call_id":"#)?;
            output.append(raw::field(block, r#""id""#).unwrap_or("null").as_bytes())?;
            output.append(br#","name":"#)?;
            output.append(raw::field(block, r#""name""#).unwrap_or("null").as_bytes())?;
            output.append(br#","arguments":""}"#)?;
        }
        r#""server_tool_use""# => {
            if raw::field(block, r#""name""#) != Some(r#""web_search""#) {
                return output.append(&[0]);
            }
            let Some(id) = raw::field(block, r#""id""#).filter(|id| raw::is_string(id)) else {
                return reject(output, b"Anthropic server_tool_use block must contain id");
            };
            write_index(output, added, source)?;
            output.append(br#","item":"#)?;
            web_search::write_item_start(output, id, r#""in_progress""#)?;
            web_search::write_block_queries(output, block)?;
            output.append(br#","sources":[]}}"#)?;
        }
        r#""thinking""# => {
            write_index(output, added, source)?;
            output.append(br#","item":{"type":"reasoning","summary":[]}"#)?;
        }
        _ => return output.append(&[0]),
    }
    output.append(b"}\n\n")
}

fn write_delta(output: &mut JsonOutput, source: &str) -> Result<(), KernelError> {
    let delta = raw::field(source, r#""delta""#).unwrap_or_default();
    let Some(kind) = raw::field(delta, r#""type""#) else {
        return reject(output, b"Anthropic content_block_delta requires delta.type");
    };
    let (event, field) = match kind {
        r#""text_delta""# => (b"response.output_text.delta".as_slice(), r#""text""#),
        r#""input_json_delta""# => (
            b"response.function_call_arguments.delta".as_slice(),
            r#""partial_json""#,
        ),
        r#""thinking_delta""# => (
            b"response.reasoning_summary_text.delta".as_slice(),
            r#""thinking""#,
        ),
        _ => return output.append(&[0]),
    };
    let text = raw::field(delta, field)
        .filter(|text| raw::is_string(text))
        .unwrap_or(r#""""#);
    write_index(output, event, source)?;
    output.append(br#","delta":"#)?;
    output.append(text.as_bytes())?;
    output.append(b"}\n\n")
}
