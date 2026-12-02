//! Gemini normalized errors over acquired JSON and UTF-8 facts.
use std::borrow::Cow;
use std::fmt::{self, Write};

use super::{error_status_needs_body, quota_error_labels, quota_http_admissible};
use crate::KernelError;
use crate::json::{
    JsonKind, JsonNode,
    provider_error::provider_error_message,
    tree::{JsonOutput, JsonTree},
};

/// Probes eligibility before the host acquires JSON or scans buffered SSE.
pub fn gemini_error_normalization_needs_body(http_status: u16) -> Result<bool, KernelError> {
    Ok(error_status_needs_body(http_status))
}

fn context_flag(tree: &JsonTree<'_>, key: &str) -> Result<bool, KernelError> {
    match tree.field(0, &[key]).map(|index| tree.nodes[index].kind) {
        Some(JsonKind::False) => Ok(false),
        Some(JsonKind::True) => Ok(true),
        _ => Err(KernelError::InvalidInput),
    }
}

/// Normalize an eligible upstream error using the acquired value, source and quota facts.
pub fn gemini_normalized_error_json(
    http_status: u16,
    body_terminal: bool,
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Option<Vec<u8>>, KernelError> {
    if raw.is_empty() {
        return Err(KernelError::InvalidInput);
    }
    let tree = JsonTree::new(nodes, raw)?;
    let parsed = context_flag(&tree, "parsed")?;
    let terminal = context_flag(&tree, "terminal")?;
    let rate = context_flag(&tree, "rate")?;
    let value = tree.field(0, &["value"]).ok_or(KernelError::InvalidInput)?;
    let source = tree
        .field(0, &["source"])
        .ok_or(KernelError::InvalidInput)?;
    if (!parsed && !matches!(nodes[value].kind, JsonKind::Null))
        || !matches!(nodes[source].kind, JsonKind::Null | JsonKind::String)
    {
        return Err(KernelError::InvalidInput);
    }
    if !quota_http_admissible(
        http_status,
        parsed && (body_terminal || terminal),
        parsed && rate,
    ) {
        return Ok(None);
    }

    let structured = parsed
        .then(|| tree.field(value, &["error"]).unwrap_or(value))
        .filter(|&error| matches!(nodes[error].kind, JsonKind::Object));
    let message = match structured {
        Some(error) => provider_error_message(&tree, error),
        None => matches!(nodes[source].kind, JsonKind::String)
            .then(|| nodes[source].text.trim())
            .filter(|message| !message.is_empty()),
    }
    .map_or_else(
        || Cow::Owned(format!("Gemini upstream returned HTTP {http_status}.")),
        Cow::Borrowed,
    );
    let (kind, code) = quota_error_labels(
        http_status,
        body_terminal || (structured.is_some() && terminal),
        structured.is_some() && rate,
    );

    let mut output = JsonOutput::default();
    let render = |output: &mut JsonOutput| -> fmt::Result {
        write!(output, r#"{{"error":{{"code":"{code}","gemini_error":"#)?;
        if let Some(error) = structured {
            output.write_str(tree.raw_value(error))?;
        } else {
            output.write_str(r#"{"message":"#)?;
            output.quoted(&message)?;
            write!(output, r#","status":{http_status}}}"#)?;
        }
        output.write_str(r#","message":"#)?;
        output.quoted(&message)?;
        write!(output, r#","param":null,"type":"{kind}"}}}}"#)
    };
    render(&mut output).map_err(|_| KernelError::Capacity)?;
    Ok(Some(output.into_bytes()))
}

#[cfg(test)]
#[path = "normalized_error_tests.rs"]
mod tests;
