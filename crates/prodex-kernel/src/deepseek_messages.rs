//! DeepSeek message normalization, tool adjacency, and metadata merging.

use std::collections::HashMap;
use std::fmt::{self, Write};

use crate::KernelError;
use crate::json::tree::{JsonOutput, JsonTree};
use crate::json::{JsonKind, JsonNode};

#[derive(Debug, Clone, Copy)]
#[repr(i64)]
pub enum DeepSeekMessageOperation {
    ThinkingMessages,
    AssistantContent,
    RepairAdjacency,
    MergeMetadata,
    MergeValueObjects,
}

pub fn transform_deepseek_messages(
    nodes: &[JsonNode<'_>],
    raw: &str,
    operation: DeepSeekMessageOperation,
) -> Result<Option<Vec<u8>>, KernelError> {
    let tree = JsonTree::new(nodes, raw)?;
    let mut output = JsonOutput::default();
    let result = match operation {
        DeepSeekMessageOperation::AssistantContent => {
            write_message(&mut output, &tree, 0, MessageEdit::AssistantContent)
        }
        _ if !matches!(tree.nodes[0].kind, JsonKind::Array) => return Ok(None),
        DeepSeekMessageOperation::ThinkingMessages => write_thinking_messages(&mut output, &tree),
        DeepSeekMessageOperation::RepairAdjacency => write_adjacent_messages(&mut output, &tree),
        DeepSeekMessageOperation::MergeMetadata => {
            let mut entries = tree.children(0);
            let Some(response) = entries.next() else {
                return Ok(None);
            };
            write_response_metadata(&mut output, &tree, response, entries.next())
        }
        DeepSeekMessageOperation::MergeValueObjects => {
            let mut entries = tree.children(0);
            let (Some(existing), Some(incoming)) = (entries.next(), entries.next()) else {
                return Ok(None);
            };
            match (tree.nodes[existing].kind, tree.nodes[incoming].kind) {
                (JsonKind::Object, JsonKind::Object) => write_merged_fields(
                    &mut output,
                    &tree,
                    Some(existing),
                    incoming,
                    MergeFields::StreamMetadata,
                ),
                (JsonKind::Object, _) => output.write_str(tree.raw_value(existing)),
                _ => output.write_str(tree.raw_value(incoming)),
            }
        }
    };
    result.map_err(|_| KernelError::Capacity)?;
    Ok(Some(output.into_bytes()))
}

fn tool_calls(tree: &JsonTree<'_>, message: usize) -> Option<usize> {
    tree.field(message, &["tool_calls"]).filter(|&index| {
        let node = &tree.nodes[index];
        matches!(node.kind, JsonKind::Array) && node.first_child.is_some()
    })
}

fn field_text<'a>(tree: &JsonTree<'a>, parent: usize, key: &str) -> Option<&'a str> {
    let node = &tree.nodes[tree.field(parent, &[key])?];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn message_has_content(tree: &JsonTree<'_>, message: usize) -> bool {
    ["content", "reasoning_content"].iter().any(|field| {
        tree.field(message, &[field]).is_some_and(|index| {
            let node = &tree.nodes[index];
            match node.kind {
                JsonKind::Null => false,
                JsonKind::String => !node.text.trim().is_empty(),
                JsonKind::Array | JsonKind::Object => node.first_child.is_some(),
                JsonKind::Number | JsonKind::False | JsonKind::True => true,
            }
        })
    })
}

#[derive(Clone, Copy)]
enum MessageEdit<'a> {
    Thinking,
    AssistantContent,
    ToolCalls {
        field: usize,
        retained: &'a [ToolPair],
    },
}

struct ToolPair {
    call: usize,
    output: usize,
}

fn write_message(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    message: usize,
    edit: MessageEdit<'_>,
) -> fmt::Result {
    let normalize = field_text(tree, message, "role") == Some("assistant")
        && match edit {
            MessageEdit::ToolCalls { retained, .. } => !retained.is_empty(),
            MessageEdit::Thinking | MessageEdit::AssistantContent => {
                tool_calls(tree, message).is_some()
            }
        };
    let content = tree.field(message, &["content"]);
    let reasoning = tree.field(message, &["reasoning_content"]);
    let fill_content =
        normalize && content.is_none_or(|index| matches!(tree.nodes[index].kind, JsonKind::Null));
    let fill_reasoning = normalize
        && matches!(edit, MessageEdit::Thinking)
        && reasoning.is_none_or(|index| !matches!(tree.nodes[index].kind, JsonKind::String));
    if !fill_content && !fill_reasoning && !matches!(edit, MessageEdit::ToolCalls { .. }) {
        return output.write_str(tree.raw_value(message));
    }

    output.write_char('{')?;
    let mut has_fields = false;
    for child in tree.children(message) {
        let retained = match edit {
            MessageEdit::ToolCalls { field, retained } if field == child => Some(retained),
            _ => None,
        };
        if retained.is_some_and(<[_]>::is_empty) {
            continue;
        }

        write_field(output, tree.nodes[child].key, &mut has_fields)?;
        if (fill_content && content == Some(child)) || (fill_reasoning && reasoning == Some(child))
        {
            output.write_str(r#""""#)?;
        } else if let Some(retained) = retained {
            output.write_char('[')?;
            let mut has_calls = false;
            for pair in retained {
                comma_if_needed(output, &mut has_calls)?;
                output.write_str(tree.raw_value(pair.call))?;
            }
            output.write_char(']')?;
        } else {
            output.write_str(tree.raw_value(child))?;
        }
    }
    if fill_content && content.is_none() {
        write_field(output, "content", &mut has_fields)?;
        output.write_str(r#""""#)?;
    }
    if fill_reasoning && reasoning.is_none() {
        write_field(output, "reasoning_content", &mut has_fields)?;
        output.write_str(r#""""#)?;
    }
    output.write_char('}')
}

fn write_thinking_messages(output: &mut JsonOutput, tree: &JsonTree<'_>) -> fmt::Result {
    output.write_char('[')?;
    let mut has_items = false;
    for message in tree.children(0) {
        comma_if_needed(output, &mut has_items)?;
        write_message(output, tree, message, MessageEdit::Thinking)?;
    }
    output.write_char(']')
}

fn write_adjacent_messages(output: &mut JsonOutput, tree: &JsonTree<'_>) -> fmt::Result {
    let mut outputs = HashMap::new();
    for message in tree.children(0) {
        if field_text(tree, message, "role") == Some("tool")
            && let Some(id) = field_text(tree, message, "tool_call_id")
            && !id.trim().is_empty()
        {
            outputs.try_reserve(1).map_err(|_| fmt::Error)?;
            outputs.entry(id).or_insert(message);
        }
    }
    // When no valid output IDs exist, the drop-unanswered path keeps other tool messages.
    let skip_tool_role = !outputs.is_empty();
    let mut retained = Vec::new();
    let mut has_items = false;
    output.write_char('[')?;
    for message in tree.children(0) {
        if skip_tool_role && field_text(tree, message, "role") == Some("tool") {
            continue;
        }
        let Some(field) = tool_calls(tree, message) else {
            comma_if_needed(output, &mut has_items)?;
            output.write_str(tree.raw_value(message))?;
            continue;
        };
        retained.clear();
        for call in tree.children(field) {
            if let Some(matched) = field_text(tree, call, "id").and_then(|id| outputs.remove(id)) {
                // The first matching call across the batch owns the first output for this ID.
                retained.try_reserve(1).map_err(|_| fmt::Error)?;
                retained.push(ToolPair {
                    call,
                    output: matched,
                });
            }
        }
        if retained.is_empty() && !message_has_content(tree, message) {
            continue;
        }
        comma_if_needed(output, &mut has_items)?;
        write_message(
            output,
            tree,
            message,
            MessageEdit::ToolCalls {
                field,
                retained: &retained,
            },
        )?;
        for pair in &retained {
            output.write_char(',')?;
            output.write_str(tree.raw_value(pair.output))?;
        }
    }
    output.write_char(']')
}

#[derive(Clone, Copy)]
enum MergeFields {
    ResponseMetadata,
    StreamMetadata,
    Replace,
}

fn write_response_metadata(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    response: usize,
    incoming: Option<usize>,
) -> fmt::Result {
    let existing = tree.field(response, &["metadata"]);
    let Some(incoming) =
        incoming.filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Object))
    else {
        return output.write_str(tree.raw_value(response));
    };
    if !matches!(tree.nodes[response].kind, JsonKind::Object)
        || existing.is_some_and(|index| !matches!(tree.nodes[index].kind, JsonKind::Object))
    {
        return output.write_str(tree.raw_value(response));
    }

    output.write_char('{')?;
    let mut has_fields = false;
    for child in tree.children(response) {
        write_field(output, tree.nodes[child].key, &mut has_fields)?;
        if Some(child) == existing {
            write_merged_fields(
                output,
                tree,
                existing,
                incoming,
                MergeFields::ResponseMetadata,
            )?;
        } else {
            output.write_str(tree.raw_value(child))?;
        }
    }
    if existing.is_none() {
        write_field(output, "metadata", &mut has_fields)?;
        write_merged_fields(output, tree, None, incoming, MergeFields::ResponseMetadata)?;
    }
    output.write_char('}')
}

fn write_merged_fields(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    existing: Option<usize>,
    incoming: usize,
    mode: MergeFields,
) -> fmt::Result {
    output.write_char('{')?;
    let mut has_fields = false;
    for child in existing.into_iter().flat_map(|index| tree.children(index)) {
        let key = tree.nodes[child].key;
        write_field(output, key, &mut has_fields)?;
        let Some(next) = tree.field(incoming, &[key]) else {
            output.write_str(tree.raw_value(child))?;
            continue;
        };
        match (mode, tree.nodes[child].kind, tree.nodes[next].kind) {
            (
                MergeFields::ResponseMetadata | MergeFields::StreamMetadata,
                JsonKind::Object,
                JsonKind::Object,
            ) => {
                write_merged_fields(output, tree, Some(child), next, MergeFields::Replace)?;
            }
            (MergeFields::ResponseMetadata, _, JsonKind::Object) => {
                output.write_str(tree.raw_value(child))?;
            }
            _ => output.write_str(tree.raw_value(next))?,
        }
    }
    for child in tree.children(incoming) {
        let key = tree.nodes[child].key;
        if existing.is_none_or(|index| tree.field(index, &[key]).is_none()) {
            write_field(output, key, &mut has_fields)?;
            output.write_str(tree.raw_value(child))?;
        }
    }
    output.write_char('}')
}

fn write_field(output: &mut JsonOutput, key: &str, has_fields: &mut bool) -> fmt::Result {
    comma_if_needed(output, has_fields)?;
    output.quoted(key)?;
    output.write_char(':')
}

fn comma_if_needed(output: &mut JsonOutput, has_items: &mut bool) -> fmt::Result {
    if *has_items {
        output.write_char(',')?;
    }
    *has_items = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deepseek_message_transform_preserves_missing_and_verbatim_results() {
        let raw = "{ }";
        let nodes = [JsonNode {
            kind: JsonKind::Object,
            first_child: None,
            next_sibling: None,
            parent: None,
            key: "",
            text: "",
            raw_start: 0,
            raw_length: raw.len(),
        }];
        for operation in [
            DeepSeekMessageOperation::ThinkingMessages,
            DeepSeekMessageOperation::RepairAdjacency,
            DeepSeekMessageOperation::MergeMetadata,
            DeepSeekMessageOperation::MergeValueObjects,
        ] {
            assert_eq!(
                transform_deepseek_messages(&nodes, raw, operation),
                Ok(None)
            );
        }
        assert_eq!(
            transform_deepseek_messages(&nodes, raw, DeepSeekMessageOperation::AssistantContent),
            Ok(Some(raw.as_bytes().to_vec()))
        );
    }
}
