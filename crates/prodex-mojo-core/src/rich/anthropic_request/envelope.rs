use crate::MojoError;
use crate::json_scan::output::JsonOutput;

use super::{AnthropicRequestKernelInput, raw};

const DEFAULT_ID: &str = r#""resp_anthropic""#;
const DEFAULT_MODEL: &str = r#""unknown""#;
const RESPONSE_FIELDS: &[u8] = br#","object":"response","created_at":"#;
const WEB_SEARCH_USAGE: &[u8] = br#","tool_usage":{"web_search":{"num_requests":"#;
const ANTHROPIC_METADATA: &[u8] = br#","metadata":{"anthropic":{"stop_reason":"#;

pub(super) fn write(
    output: &mut JsonOutput,
    input: AnthropicRequestKernelInput<'_>,
) -> Result<(), MojoError> {
    let blocks = input
        .blocks
        .filter(|blocks| !blocks.is_empty())
        .ok_or(MojoError::InvalidInput)?;
    let source = input.content.unwrap_or_default();
    let (id, model) = if input.choice_kind == -1 {
        if !object(source) {
            return Err(MojoError::InvalidInput);
        }
        (
            raw::field(source, r#""id""#),
            raw::field(source, r#""model""#),
        )
    } else {
        (input.id, input.model)
    };
    write_start(output, id, model, input.created_at, blocks)?;
    if input.choice_kind == -1 {
        write_raw_metadata(output, source)?;
    } else {
        write_selected_metadata(output, input)?;
    }
    output.append(b"}")
}

pub(super) fn write_start(
    output: &mut JsonOutput,
    id: Option<&str>,
    model: Option<&str>,
    created_at: u64,
    blocks: &str,
) -> Result<(), MojoError> {
    let id = id.filter(|id| raw::is_string(id)).unwrap_or(DEFAULT_ID);
    let model = model
        .filter(|model| raw::is_string(model))
        .unwrap_or(DEFAULT_MODEL);

    output.append(br#"{"id":"#)?;
    output.append(id.as_bytes())?;
    output.append(RESPONSE_FIELDS)?;
    output.unsigned(created_at)?;
    output.append(br#","model":"#)?;
    output.append(model.as_bytes())?;
    output.append(br#","output":"#)?;
    output.append(blocks.as_bytes())
}

fn object(raw: &str) -> bool {
    raw.starts_with('{') && raw.ends_with('}')
}

fn unsigned(raw: &str) -> Option<u64> {
    raw.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| raw.parse().ok())
        .flatten()
}

fn raw_unsigned(raw: &str) -> Option<u64> {
    unsigned(raw).filter(|&number| number != 0 || raw == "0")
}

fn write_usage(output: &mut JsonOutput, input: u64, completion: u64) -> Result<(), MojoError> {
    output.append(br#","usage":{"input_tokens":"#)?;
    output.unsigned(input)?;
    output.append(br#","output_tokens":"#)?;
    output.unsigned(completion)?;
    output.append(br#","total_tokens":"#)?;
    output.unsigned(input.saturating_add(completion))?;
    output.append(b"}")
}

fn write_raw_metadata(output: &mut JsonOutput, source: &str) -> Result<(), MojoError> {
    if let Some(usage) = raw::field(source, r#""usage""#).filter(|usage| object(usage)) {
        let tokens = |key| raw::field(usage, key).and_then(raw_unsigned).unwrap_or(0);
        write_usage(
            output,
            tokens(r#""input_tokens""#),
            tokens(r#""output_tokens""#),
        )?;
        let search_count = raw::field(usage, r#""server_tool_use""#)
            .and_then(|usage| raw::field(usage, r#""web_search_requests""#))
            .and_then(raw_unsigned);
        if let Some(count) = search_count {
            output.append(WEB_SEARCH_USAGE)?;
            output.unsigned(count)?;
            output.append(b"}}")?;
        }
    }
    if let Some(reason) = raw::field(source, r#""stop_reason""#) {
        output.append(ANTHROPIC_METADATA)?;
        output.append(reason.as_bytes())?;
        output.append(b"}}")?;
    }
    Ok(())
}

fn write_selected_metadata(
    output: &mut JsonOutput,
    input: AnthropicRequestKernelInput<'_>,
) -> Result<(), MojoError> {
    if input.choice_kind & 1 != 0 {
        write_usage(
            output,
            input.count,
            input.max_tokens.and_then(unsigned).unwrap_or(0),
        )?;
    }
    if input.choice_kind & 2 != 0 {
        output.append(WEB_SEARCH_USAGE)?;
        output.append(input.tool_use_id.unwrap_or_default().as_bytes())?;
        output.append(b"}}")?;
    }
    if input.choice_kind & 4 != 0 {
        output.append(ANTHROPIC_METADATA)?;
        output.append(input.arguments.unwrap_or_default().as_bytes())?;
        output.append(b"}}")?;
    }
    Ok(())
}
