use std::fmt::{self, Write};

use super::{
    JsonKind, JsonOutput, JsonTree, array_children, comma_if_needed, field, first_choice, unsigned,
    write_output_text, write_response_prefix, write_usage_fields,
};
use crate::json::openai_compat_rtk::write_arguments;

pub(super) fn write(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    response: usize,
    fallback_created: u64,
) -> fmt::Result {
    let response = Some(response);
    let response_id = tree
        .string_at(field(tree, response, &["id"]))
        .unwrap_or("resp_prodex");
    let model = tree
        .string_at(field(tree, response, &["model"]))
        .unwrap_or("unknown");
    let created = unsigned(tree, field(tree, response, &["created"])).unwrap_or(fallback_created);
    write_response_prefix(output, response_id, created, model)?;

    let message = field(tree, first_choice(tree, response), &["message"]);
    let mut wrote = false;
    if let Some(content) = content_plan(tree, field(tree, message, &["content"])) {
        let role = tree
            .string_at(field(tree, message, &["role"]))
            .unwrap_or("assistant");
        output.write_str(r#"{"type":"message","role":"#)?;
        output.quoted(role)?;
        output.write_str(r#","content":["#)?;
        content.write(output, tree)?;
        output.write_str("]}")?;
        wrote = true;
    }
    for tool in array_children(tree, field(tree, message, &["tool_calls"])) {
        let function = tree.field(tool, &["function"]);
        if let Some(name) = tree.string_at(field(tree, function, &["name"])) {
            comma_if_needed(output, &mut wrote)?;
            write_tool_call(output, tree, tool, function, name)?;
        }
    }
    output.write_char(']')?;

    let usage = field(tree, response, &["usage"]);
    if let Some(input) = unsigned(tree, field(tree, usage, &["prompt_tokens", "input_tokens"])) {
        let generated = unsigned(
            tree,
            field(tree, usage, &["completion_tokens", "output_tokens"]),
        )
        .unwrap_or(0);
        let total = unsigned(tree, field(tree, usage, &["total_tokens"]))
            .unwrap_or_else(|| input.wrapping_add(generated));
        output.write_str(",\"usage\":")?;
        write_usage_fields(output, input, generated, total)?;
        output.write_char('}')?;
    }
    output.write_char('}')
}

enum Content<'a> {
    Text(&'a str),
    Blocks(usize),
    Joined(usize),
}

impl Content<'_> {
    fn write(self, output: &mut JsonOutput, tree: &JsonTree<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => write_output_text(output, text),
            Self::Blocks(array) => {
                for (index, text) in array_texts(tree, array).enumerate() {
                    if index != 0 {
                        output.write_char(',')?;
                    }
                    write_output_text(output, text)?;
                }
                Ok(())
            }
            Self::Joined(array) => {
                output.write_str(r#"{"type":"output_text","text":""#)?;
                for (index, text) in array_texts(tree, array).enumerate() {
                    if index != 0 {
                        output.write_str(r"\n")?;
                    }
                    output.escaped(text)?;
                }
                output.write_str(r#""}"#)
            }
        }
    }
}

fn array_texts<'a, 'tree>(
    tree: &'tree JsonTree<'a>,
    array: usize,
) -> impl Iterator<Item = &'a str> + 'tree {
    tree.children(array)
        .filter_map(|index| {
            tree.string_at(field(tree, Some(index), &["text"]))
                .or_else(|| tree.string_at(field(tree, Some(index), &["content"])))
        })
        .filter(|text| !text.is_empty())
}

fn content_plan<'a>(tree: &JsonTree<'a>, index: Option<usize>) -> Option<Content<'a>> {
    let index = index?;
    if matches!(tree.nodes[index].kind, JsonKind::Array) {
        return array_texts(tree, index)
            .next()
            .map(|_| Content::Blocks(index));
    }

    // Nested content can fall back to the nearest containing output_text.
    let mut cursor = Some(index);
    let mut fallback = None;
    while let Some(index) = cursor {
        match tree.nodes[index].kind {
            JsonKind::String => {
                let text = tree.nodes[index].text;
                return (!text.is_empty()).then_some(Content::Text(text));
            }
            JsonKind::Array => {
                if array_texts(tree, index).next().is_some() {
                    return Some(Content::Joined(index));
                }
                break;
            }
            JsonKind::Object => {
                if let Some(text) = tree.string_at(field(tree, Some(index), &["text"])) {
                    return (!text.is_empty()).then_some(Content::Text(text));
                }
                fallback = tree
                    .string_at(field(tree, Some(index), &["output_text"]))
                    .or(fallback);
                cursor = tree.field(index, &["content"]);
            }
            _ => break,
        }
    }
    fallback.filter(|text| !text.is_empty()).map(Content::Text)
}

fn write_tool_call(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    tool: usize,
    function: Option<usize>,
    flat_name: &str,
) -> fmt::Result {
    let id = tree
        .string_at(field(tree, Some(tool), &["id"]))
        .unwrap_or("call_prodex");
    let (namespace, name) = flat_name
        .split_once('.')
        .map(|(namespace, name)| (namespace.trim(), name))
        .filter(|(namespace, name)| !namespace.is_empty() && !name.is_empty())
        .map_or((None, flat_name), |(namespace, name)| {
            (Some(namespace), name)
        });
    let arguments = field(tree, function, &["arguments"])
        .map(|index| {
            tree.string_at(Some(index))
                .unwrap_or_else(|| tree.raw_value(index))
        })
        .unwrap_or("{}");

    output.write_str(r#"{"type":"function_call","call_id":"#)?;
    output.quoted(id)?;
    output.write_str(r#","name":"#)?;
    output.quoted(name)?;
    output.write_str(r#","arguments":"#)?;
    write_arguments(output, flat_name, arguments)?;
    if let Some(namespace) = namespace {
        output.write_str(r#","namespace":"#)?;
        output.quoted(namespace)?;
    }
    output.write_char('}')
}
