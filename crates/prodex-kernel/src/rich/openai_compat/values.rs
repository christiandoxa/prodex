use std::fmt::Write;

use super::{OpenAiCompatError, bounded_input_size};
use crate::json::tree::render;

/// Build one Responses output-text content object.
pub fn openai_compat_output_text(text: &str) -> Result<Vec<u8>, OpenAiCompatError> {
    bounded_input_size([Some(text)])?;
    render(|writer| {
        writer.write_str(r#"{"text":"#)?;
        writer.quoted(text)?;
        writer.write_str(r#","type":"output_text"}"#)
    })
}

/// Build the normalized Responses usage object.
pub fn openai_compat_response_usage(
    input_tokens: u64,
    output_tokens: u64,
    total_tokens: u64,
    total_tokens_present: bool,
) -> Result<Vec<u8>, OpenAiCompatError> {
    let total = if total_tokens_present {
        total_tokens
    } else {
        input_tokens.wrapping_add(output_tokens)
    };
    render(|writer| {
        write!(
            writer,
            r#"{{"input_tokens":{input_tokens},"output_tokens":{output_tokens},"total_tokens":{total}}}"#
        )
    })
}

/// Split a flat tool name into a Responses namespace and name.
pub fn openai_compat_split_tool_name(name: &str) -> Result<Vec<u8>, OpenAiCompatError> {
    bounded_input_size([Some(name)])?;
    let qualified = name
        .split_once('.')
        .map(|(namespace, local)| (namespace.trim(), local))
        .filter(|(namespace, local)| !namespace.is_empty() && !local.is_empty());
    render(|writer| {
        writer.write_str(r#"{"name":"#)?;
        if let Some((namespace, local)) = qualified {
            writer.quoted(local)?;
            writer.write_str(r#","namespace":"#)?;
            writer.quoted(namespace)?;
        } else {
            writer.quoted(name)?;
        }
        writer.write_char('}')
    })
}
