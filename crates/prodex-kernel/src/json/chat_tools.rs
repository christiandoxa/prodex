//! Tool declarations and choices for the Responses-to-Chat bridge.

mod shapes;

use super::chat_tool_names::{NamespaceFormat, write_qualified_name};
use super::tree::{JsonOutput, JsonTree};
use super::{ChatToolOperation, JsonKind, JsonNode};
use crate::KernelError;
use std::fmt::{self, Write};

const FUNCTION_START: &str = r#"{"type":"function","function":{"name":"#;

fn text_at<'a>(tree: &JsonTree<'a>, index: usize) -> Option<&'a str> {
    let node = &tree.nodes[index];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn text_field<'a>(tree: &JsonTree<'a>, index: usize, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|&key| text_at(tree, tree.field(index, &[key])?))
}

fn array_field(tree: &JsonTree<'_>, index: usize, key: &str) -> Option<usize> {
    let field = tree.field(index, &[key])?;
    matches!(tree.nodes[field].kind, JsonKind::Array).then_some(field)
}

fn nonblank(text: &&str) -> bool {
    !text.trim().is_empty()
}

fn is_web_search(kind: &str) -> bool {
    matches!(kind, "web_search" | "web_search_preview") || kind.starts_with("web_search_preview_")
}

fn tool_choice(tree: &JsonTree<'_>, output: &mut JsonOutput) -> Result<bool, fmt::Error> {
    let Some(index) = tree.field(0, &["tool_choice"]) else {
        return Ok(false);
    };
    if let Some(choice) = text_at(tree, index) {
        if matches!(choice, "auto" | "none" | "required") {
            output.quoted(choice)?;
            return Ok(true);
        }
        return Ok(false);
    }

    let kind = text_field(tree, index, &["type"]).unwrap_or_default();
    let mcp = kind.starts_with("mcp");
    if !mcp && kind != "function" {
        return Ok(false);
    }
    let nested = tree.field(index, &["function"]);
    let Some(name) = text_field(tree, index, &["name"])
        .or_else(|| text_field(tree, nested?, &["name"]))
        .filter(nonblank)
    else {
        return Ok(false);
    };
    let namespace = text_field(
        tree,
        index,
        &[
            "namespace",
            "server_label",
            "mcp_server_name",
            "server_name",
        ],
    )
    .or_else(|| text_field(tree, nested?, &["namespace"]))
    .filter(nonblank);
    output.write_str(FUNCTION_START)?;
    if let Some(namespace) = namespace {
        let format = if mcp && !namespace.starts_with("mcp__") {
            NamespaceFormat::AddMcpPrefix
        } else {
            NamespaceFormat::AsProvided
        };
        write_qualified_name(output, namespace, name, format)?;
    } else {
        output.quoted(name)?;
    }
    output.write_str("}}")?;
    Ok(true)
}

fn web_options(tree: &JsonTree<'_>, output: &mut JsonOutput) -> Result<bool, fmt::Error> {
    let Some(tool) = array_field(tree, 0, "tools").and_then(|tools| {
        tree.children(tools)
            .find(|&tool| text_field(tree, tool, &["type"]).is_some_and(is_web_search))
    }) else {
        return Ok(false);
    };
    output.write_char('{')?;
    let size = text_field(tree, tool, &["search_context_size", "context_size"])
        .filter(|size| matches!(*size, "low" | "medium" | "high"));
    if let Some(size) = size {
        output.write_str(r#""search_context_size":"#)?;
        output.quoted(size)?;
    }
    let mut emitted = size.is_some();
    for (key, aliases) in [
        ("allowed_domains", &["allowed_domains"][..]),
        ("blocked_domains", &["blocked_domains"][..]),
        ("max_uses", &["max_uses"][..]),
        ("user_location", &["user_location", "location"][..]),
    ] {
        if let Some(value) = tree.field(tool, aliases) {
            if emitted {
                output.write_char(',')?;
            }
            write!(output, r#""{key}":{}"#, tree.raw_value(value))?;
            emitted = true;
        }
    }
    output.write_char('}')?;
    Ok(true)
}

fn without_web_options(tree: &JsonTree<'_>, output: &mut JsonOutput) -> Result<bool, fmt::Error> {
    let Some(removed) = tree.field(0, &["web_search_options"]) else {
        return Ok(false);
    };
    output.write_char('{')?;
    for (position, index) in tree
        .children(0)
        .filter(|&index| index != removed)
        .enumerate()
    {
        if position > 0 {
            output.write_char(',')?;
        }
        output.quoted(tree.nodes[index].key)?;
        output.write_char(':')?;
        output.write_str(tree.raw_value(index))?;
    }
    output.write_char('}')?;
    Ok(true)
}

fn flatten_name(tree: &JsonTree<'_>, output: &mut JsonOutput) -> Result<bool, fmt::Error> {
    if !matches!(tree.nodes[0].kind, JsonKind::Array) {
        return Ok(false);
    }
    let mut children = tree.children(0);
    let namespace = children.next().and_then(|index| text_at(tree, index));
    let name = children.next().and_then(|index| text_at(tree, index));
    if let (Some(namespace), Some(name)) = (namespace, name) {
        write_qualified_name(output, namespace, name, NamespaceFormat::AsProvided)?;
        return Ok(true);
    }
    Ok(false)
}

/// Translate a requested tool shape from a borrowed parsed JSON document.
pub fn transform_chat_tools(
    nodes: &[JsonNode<'_>],
    raw: &str,
    operation: ChatToolOperation,
    thinking: bool,
) -> Result<Option<Vec<u8>>, KernelError> {
    let tree = JsonTree::new(nodes, raw)?;
    let mut output = JsonOutput::default();
    let present = match operation {
        ChatToolOperation::Tools => shapes::tools(&tree, &mut output),
        ChatToolOperation::Choice if thinking => Ok(false),
        ChatToolOperation::Choice => tool_choice(&tree, &mut output),
        ChatToolOperation::WebSearchOptions => web_options(&tree, &mut output),
        ChatToolOperation::WithoutWebSearch => without_web_options(&tree, &mut output),
        ChatToolOperation::FlattenName => flatten_name(&tree, &mut output),
    }
    .map_err(|_| KernelError::Capacity)?;
    Ok(present.then(|| output.into_bytes()))
}
