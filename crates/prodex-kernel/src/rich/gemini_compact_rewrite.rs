use std::fmt::{self, Write};

use crate::KernelError;
use crate::json::tree::{JsonOutput, JsonTree};
use crate::json::{JsonKind, JsonNode};

const MAX_BYTES: usize = 16_777_216;
const INSTRUCTIONS: &str = concat!(
    "Compact the supplied coding-agent transcript into one durable continuation summary. ",
    "Preserve the user's goals, repository instructions, decisions, files changed, exact identifiers, ",
    "commands and test results, unresolved failures, current worktree state, and the next concrete steps. ",
    "Remove redundant narration and obsolete intermediate reasoning. Do not call tools. ",
    "Return only the continuation summary, with no preamble or completion claim.",
);
const SUMMARY_PREFIX: &str = concat!(
    "Another language model started to solve this problem and produced a summary of its thinking process. ",
    "You also have access to the state of the tools that were used by that language model. ",
    "Use this to build on the work that has already been done and avoid duplicating work. ",
    "Here is the summary produced by the other language model, use the information in this summary to assist with your own analysis:",
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum GeminiCompactErrorReason {
    Provider = 0,
    Timeout = 1,
    Unavailable = 2,
    Unsupported = 3,
    InvalidResponse = 4,
}

pub fn gemini_compact_request_json(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Vec<u8>, KernelError> {
    let tree = compact_tree(nodes, raw)?;
    let input = tree.field(0, &["input"]).ok_or(KernelError::InvalidInput)?;
    if !matches!(tree.nodes[input].kind, JsonKind::Array) {
        return Err(KernelError::InvalidInput);
    }

    let mut output = JsonOutput::default();
    let capacity = |_| KernelError::Capacity;
    output.write_char('{').map_err(capacity)?;
    for index in tree.children(0) {
        let node = &tree.nodes[index];
        // Keep previous_response_id so compaction still uses the owning profile.
        if matches!(
            node.key,
            "include"
                | "instructions"
                | "model"
                | "parallel_tool_calls"
                | "prompt_cache_key"
                | "prodex_gemini_compaction"
                | "stream"
                | "store"
                | "text"
                | "tool_choice"
                | "tools"
        ) {
            continue;
        }
        output.quoted(node.key).map_err(capacity)?;
        output.write_char(':').map_err(capacity)?;
        if node.key == "input" {
            if !matches!(node.kind, JsonKind::Array) {
                return Err(KernelError::InvalidInput);
            }
            write_request_input(&mut output, &tree, index).map_err(capacity)?;
        } else {
            output.write_str(tree.raw_value(index)).map_err(capacity)?;
        }
        output.write_char(',').map_err(capacity)?;
    }

    output.write_str(r#""instructions":"#).map_err(capacity)?;
    output.quoted(INSTRUCTIONS).map_err(capacity)?;
    output
        .write_str(concat!(
            r#","model":"chat-compression-default","parallel_tool_calls":false"#,
            r#","prodex_gemini_compaction":true,"stream":false,"store":false}"#,
        ))
        .map_err(capacity)?;
    Ok(output.into_bytes())
}

fn write_request_input(output: &mut JsonOutput, tree: &JsonTree<'_>, index: usize) -> fmt::Result {
    output.write_char('[')?;
    for item in tree.children(index) {
        output.write_str(tree.raw_value(item))?;
        output.write_char(',')?;
    }
    output
        .write_str(r#"{"type":"message","role":"user","content":[{"type":"input_text","text":"#)?;
    output.quoted(INSTRUCTIONS)?;
    output.write_str("}]}]")
}

pub fn gemini_compact_summary_json(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Option<Vec<u8>>, KernelError> {
    let tree = compact_tree(nodes, raw)?;
    if !matches!(tree.nodes[0].kind, JsonKind::Object) {
        return Err(KernelError::InvalidInput);
    }
    let root = tree
        .field(0, &["response"])
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Object))
        .filter(|_| string_field(&tree, 0, "traceId").is_some())
        .unwrap_or(0);

    let mut output = JsonOutput::default();
    if let Some(message) =
        first_array_item(&tree, root, "choices").and_then(|choice| tree.field(choice, &["message"]))
    {
        write_message_content(&mut output, &tree, message).map_err(|_| KernelError::Capacity)?;
    }
    if !output.is_empty() {
        return Ok(Some(output.into_bytes()));
    }

    if let Some(items) = tree
        .field(root, &["output"])
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Array))
    {
        for item in tree.children(items) {
            if string_field(&tree, item, "type") == Some("message") {
                write_message_content(&mut output, &tree, item)
                    .map_err(|_| KernelError::Capacity)?;
            }
        }
    }
    if !output.is_empty() {
        return Ok(Some(output.into_bytes()));
    }

    if let Some(parts) = first_array_item(&tree, root, "candidates")
        .and_then(|candidate| tree.field(candidate, &["content"]))
        .and_then(|content| tree.field(content, &["parts"]))
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Array))
    {
        for part in tree.children(parts) {
            let thought = tree
                .field(part, &["thought"])
                .is_some_and(|index| matches!(tree.nodes[index].kind, JsonKind::True));
            if !thought && let Some(text) = string_field(&tree, part, "text") {
                append_text(&mut output, text).map_err(|_| KernelError::Capacity)?;
            }
        }
    }
    if output.is_empty()
        && let Some(text) = string_field(&tree, root, "output_text")
    {
        append_text(&mut output, text).map_err(|_| KernelError::Capacity)?;
    }
    Ok((!output.is_empty()).then(|| output.into_bytes()))
}

fn compact_tree<'a>(nodes: &'a [JsonNode<'a>], raw: &'a str) -> Result<JsonTree<'a>, KernelError> {
    if raw.is_empty() || raw.len() > MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    JsonTree::new(nodes, raw)
}

fn first_array_item(tree: &JsonTree<'_>, parent: usize, key: &str) -> Option<usize> {
    let array = tree.field(parent, &[key])?;
    let node = &tree.nodes[array];
    node.first_child
        .filter(|_| matches!(node.kind, JsonKind::Array))
}

fn string_field<'a>(tree: &JsonTree<'a>, parent: usize, key: &str) -> Option<&'a str> {
    let node = &tree.nodes[tree.field(parent, &[key])?];
    (matches!(node.kind, JsonKind::String)).then_some(node.text)
}

fn write_message_content(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    message: usize,
) -> fmt::Result {
    let Some(index) = tree.field(message, &["content"]) else {
        return Ok(());
    };
    let content = &tree.nodes[index];
    match content.kind {
        JsonKind::String => append_text(output, content.text)?,
        JsonKind::Array => {
            for part in tree.children(index) {
                if let Some(text) = string_field(tree, part, "text") {
                    append_text(output, text)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn append_text(output: &mut JsonOutput, text: &str) -> fmt::Result {
    let text = text.trim();
    if text.is_empty() {
        return Ok(());
    }
    if !output.is_empty() {
        output.write_char('\n')?;
    }
    output.write_str(text)
}

pub fn gemini_compact_response_body(summary: &str) -> Result<Vec<u8>, KernelError> {
    if summary.len() > MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let mut output = JsonOutput::default();
    let capacity = |_| KernelError::Capacity;
    output
        .write_str(r#"{"output":[{"type":"message","role":"user","content":[{"type":"input_text","text":""#)
        .map_err(capacity)?;
    output.escaped(SUMMARY_PREFIX).map_err(capacity)?;
    output.write_str(r"\n\n").map_err(capacity)?;
    output.escaped(summary.trim()).map_err(capacity)?;
    output.write_str(r#""}]}]}"#).map_err(capacity)?;
    Ok(output.into_bytes())
}

pub fn gemini_compact_error_reason(message: &str) -> Result<GeminiCompactErrorReason, KernelError> {
    if message.len() > MAX_BYTES {
        return Err(KernelError::InvalidOutput);
    }
    let contains_any = |needles: &[&str]| {
        needles.iter().any(|needle| {
            message
                .as_bytes()
                .windows(needle.len())
                .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
        })
    };
    let reason = if contains_any(&["timed out", "timeout"]) {
        GeminiCompactErrorReason::Timeout
    } else if contains_any(&[
        "unavailable",
        "connection refused",
        "could not connect",
        "failed to spawn",
    ]) {
        GeminiCompactErrorReason::Unavailable
    } else if contains_any(&["unsupported"]) {
        GeminiCompactErrorReason::Unsupported
    } else if contains_any(&[
        "parse",
        "missing",
        "no summary",
        "invalid",
        "unexpectedly returned",
    ]) {
        GeminiCompactErrorReason::InvalidResponse
    } else {
        GeminiCompactErrorReason::Provider
    };
    Ok(reason)
}

#[cfg(test)]
mod tests {
    use super::{GeminiCompactErrorReason, gemini_compact_error_reason};

    #[test]
    fn gemini_compact_error_reason_preserves_ordered_classification() {
        use GeminiCompactErrorReason::{
            InvalidResponse, Provider, Timeout, Unavailable, Unsupported,
        };

        for (message, reason) in [
            ("Connection refused: TiMeD OuT", Timeout),
            ("unSUPPORTED: FAILED TO SPAWN", Unavailable),
            ("missing or UnSuPpOrTeD", Unsupported),
            ("unexpectedly returned an empty body", InvalidResponse),
            ("provider error", Provider),
        ] {
            assert_eq!(gemini_compact_error_reason(message), Ok(reason));
        }
    }
}
