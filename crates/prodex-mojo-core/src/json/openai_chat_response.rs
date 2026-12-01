use std::fmt::{self, Write};

use super::tree::{JsonOutput, JsonTree};
use super::{JsonKind, JsonNode};
use crate::MojoError;

mod bridge;
mod completion;
mod rtk;
mod stream;

/// Convert a parsed chat completion response to the Responses JSON body.
pub fn transform_openai_chat_response(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Vec<u8>, MojoError> {
    let tree = JsonTree::new(nodes, raw)?;
    let response = response_node(&tree)?;
    let created =
        unsigned(&tree, tree.field(0, &["fallback_created_at"])).ok_or(MojoError::InvalidInput)?;
    render(|output| completion::write(output, &tree, response, created))
}

/// Extract the chat-compatibility bridge metadata from its raw response context.
pub fn transform_chat_bridge_metadata(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Vec<u8>, MojoError> {
    let tree = JsonTree::new(nodes, raw)?;
    let response = response_node(&tree)?;
    render(|output| bridge::write_metadata(output, &tree, response))
}

/// Map bridge usage from a borrowed [usage, provider-metadata-key] array.
pub fn transform_chat_bridge_usage(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Vec<u8>, MojoError> {
    let tree = JsonTree::new(nodes, raw)?;
    if !matches!(tree.nodes[0].kind, JsonKind::Array) {
        return Err(MojoError::InvalidInput);
    }
    let mut entries = tree.children(0);
    let usage = entries.next().ok_or(MojoError::InvalidInput)?;
    let key = string(&tree, entries.next()).ok_or(MojoError::InvalidInput)?;
    render(|output| bridge::write_usage(output, &tree, usage, key))
}

/// Convert a buffered chat-compatible response with prepared tool call plans.
pub fn transform_chat_bridge_response(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Vec<u8>, MojoError> {
    let tree = JsonTree::new(nodes, raw)?;
    if !matches!(tree.nodes[0].kind, JsonKind::Object) {
        return Err(MojoError::InvalidInput);
    }
    render(|output| bridge::write_response(output, &tree))
}

/// Convert one parsed generic chat-completion SSE event to a Responses event.
pub fn transform_openai_chat_stream_event(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Option<Vec<u8>>, MojoError> {
    let tree = JsonTree::new(nodes, raw)?;
    let response = response_node(&tree)?;
    stream::Event::openai(&tree, response)
        .map(|event| render(|output| event.write(output)))
        .transpose()
}

/// Convert one parsed DeepSeek chat-completion SSE event to a Responses event.
pub fn transform_deepseek_chat_stream_event(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Option<Vec<u8>>, MojoError> {
    let tree = JsonTree::new(nodes, raw)?;
    let response = response_node(&tree)?;
    stream::Event::deepseek(&tree, response)
        .map(|event| render(|output| event.write(output)))
        .transpose()
}

fn render(write: impl FnOnce(&mut JsonOutput) -> fmt::Result) -> Result<Vec<u8>, MojoError> {
    let mut output = JsonOutput::default();
    // The measured bridge reported an unrenderable plan as Capacity.
    write(&mut output).map_err(|_| MojoError::Capacity)?;
    Ok(output.into_bytes())
}

fn response_node(tree: &JsonTree<'_>) -> Result<usize, MojoError> {
    tree.field(0, &["response"]).ok_or(MojoError::InvalidInput)
}

fn field(tree: &JsonTree<'_>, parent: Option<usize>, keys: &[&str]) -> Option<usize> {
    tree.field(parent?, keys)
}

fn string<'a>(tree: &JsonTree<'a>, index: Option<usize>) -> Option<&'a str> {
    let node = &tree.nodes[index?];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn string_field<'a>(tree: &JsonTree<'a>, index: Option<usize>, key: &str) -> Option<&'a str> {
    string(tree, field(tree, index, &[key]))
}

fn unsigned(tree: &JsonTree<'_>, index: Option<usize>) -> Option<u64> {
    let index = index.filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Number))?;
    let raw = tree.raw_value(index);
    if !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

fn array_children<'a>(
    tree: &'a JsonTree<'_>,
    array: Option<usize>,
) -> impl Iterator<Item = usize> + 'a {
    array
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Array))
        .into_iter()
        .flat_map(|index| tree.children(index))
}

fn first_choice(tree: &JsonTree<'_>, response: Option<usize>) -> Option<usize> {
    array_children(tree, field(tree, response, &["choices"])).next()
}

fn write_response_prefix(
    output: &mut JsonOutput,
    response_id: &str,
    created: u64,
    model: &str,
) -> fmt::Result {
    output.write_str(r#"{"id":"#)?;
    output.quoted(response_id)?;
    write!(
        output,
        ",\"object\":\"response\",\"created_at\":{created},\"model\":"
    )?;
    output.quoted(model)?;
    output.write_str(",\"output\":[")
}

fn write_output_text(output: &mut JsonOutput, text: &str) -> fmt::Result {
    output.write_str(r#"{"type":"output_text","text":"#)?;
    output.quoted(text)?;
    output.write_char('}')
}

fn write_usage_fields(
    output: &mut JsonOutput,
    input: u64,
    generated: u64,
    total: u64,
) -> fmt::Result {
    write!(
        output,
        "{{\"input_tokens\":{input},\"output_tokens\":{generated},\"total_tokens\":{total}"
    )
}

fn comma_if_needed(output: &mut JsonOutput, wrote: &mut bool) -> fmt::Result {
    if *wrote {
        output.write_char(',')?;
    }
    *wrote = true;
    Ok(())
}
