use std::fmt::{self, Write};

use super::{JsonKind, JsonOutput, JsonTree, Rejection, comma_if_needed, write_tool_name};
use crate::json_scan::{scan_value, skip_whitespace};

#[derive(Clone, Copy)]
enum Role {
    System,
    Assistant,
    User,
    ToolResult,
}

fn role(tree: &JsonTree<'_>, message: usize) -> Role {
    match tree.string_field(message, &["role"]) {
        Some("system" | "developer") => Role::System,
        Some("assistant") => Role::Assistant,
        Some("tool") => Role::ToolResult,
        _ => Role::User,
    }
}

fn calls(tree: &JsonTree<'_>, message: usize) -> Option<usize> {
    tree.field(message, &["tool_calls"])
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Array))
}

fn has_blocks(tree: &JsonTree<'_>, message: usize, source_role: Role) -> bool {
    match source_role {
        Role::System => false,
        Role::ToolResult => true,
        Role::User | Role::Assistant => {
            tree.string_field(message, &["content"])
                .is_some_and(|text| !text.is_empty())
                || calls(tree, message).is_some_and(|index| tree.nodes[index].first_child.is_some())
        }
    }
}

pub(super) fn validate(tree: &JsonTree<'_>, messages: Option<usize>) -> Result<usize, Rejection> {
    let messages = messages
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Array))
        .ok_or("translated Responses request must contain messages")?;
    let mut has_message = false;
    for message in tree.children(messages) {
        if !matches!(tree.nodes[message].kind, JsonKind::Object) {
            return Err("translated message must be an object".into());
        }
        if let Some(calls) = calls(tree, message) {
            for call in tree.children(calls) {
                validate_call(tree, call)?;
            }
        }
        has_message |= has_blocks(tree, message, role(tree, message));
    }
    if !has_message {
        return Err("Responses request must contain at least one user or assistant message".into());
    }
    Ok(messages)
}

fn validate_call(tree: &JsonTree<'_>, call: usize) -> Result<(), Rejection> {
    let function = tree
        .field(call, &["function"])
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Object))
        .ok_or("function call must contain function")?;
    if tree.string_field(function, &["name"]).is_none() {
        return Err("function call must contain name".into());
    }
    if let Some(arguments) = tree.string_field(function, &["arguments"]) {
        let value = skip_whitespace(arguments.as_bytes());
        if !scan_value(value, 0).is_some_and(|rest| skip_whitespace(rest).is_empty()) {
            return Err("function call arguments must be valid JSON".into());
        }
        if !value.starts_with(b"{") {
            return Err("function call arguments must be a JSON object".into());
        }
    }
    Ok(())
}

pub(super) fn write_messages(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    messages: usize,
) -> fmt::Result {
    let mut remaining = tree
        .children(messages)
        .filter_map(|index| {
            let source_role = role(tree, index);
            has_blocks(tree, index, source_role).then_some((index, source_role))
        })
        .peekable();

    output.write_char('[')?;
    let mut wrote_group = false;
    while let Some((_, source_role)) = remaining.peek().copied() {
        let assistant = matches!(source_role, Role::Assistant);
        let same_role = |&(_, role): &(usize, Role)| matches!(role, Role::Assistant) == assistant;
        let group = remaining.clone().take_while(same_role);

        comma_if_needed(output, &mut wrote_group)?;
        output.write_str(r#"{"content":["#)?;
        let mut wrote = false;
        // Tool results lead each user group, with both block orders preserved.
        while let Some((index, role)) = remaining.next_if(same_role) {
            if matches!(role, Role::ToolResult) {
                comma_if_needed(output, &mut wrote)?;
                write_tool_result(output, tree, index)?;
            }
        }
        for (index, role) in group {
            if !matches!(role, Role::ToolResult) {
                write_non_tool_blocks(output, tree, index, &mut wrote)?;
            }
        }
        output.write_str("],\"role\":")?;
        output.quoted(if assistant { "assistant" } else { "user" })?;
        output.write_char('}')?;
    }
    output.write_char(']')
}

pub(super) fn write_system(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    messages: usize,
) -> fmt::Result {
    let mut system = tree
        .children(messages)
        .filter(|&index| matches!(role(tree, index), Role::System))
        .filter_map(|index| tree.string_field(index, &["content"]))
        .peekable();
    let Some(first) = system.next() else {
        return Ok(());
    };
    if first.is_empty() && system.peek().is_none() {
        return Ok(());
    }

    output.write_str(",\"system\":\"")?;
    output.escaped(first)?;
    for content in system {
        output.write_str(r"\n\n")?;
        output.escaped(content)?;
    }
    output.write_char('"')
}

fn write_tool_result(output: &mut JsonOutput, tree: &JsonTree<'_>, message: usize) -> fmt::Result {
    let content = tree.string_field(message, &["content"]).unwrap_or_default();
    let id = tree
        .string_field(message, &["tool_call_id"])
        .unwrap_or("call_prodex");
    output.write_str(r#"{"content":"#)?;
    output.quoted(content)?;
    output.write_str(r#","tool_use_id":"#)?;
    output.quoted(id)?;
    output.write_str(r#","type":"tool_result"}"#)
}

fn write_tool_use(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    message: usize,
    call: usize,
) -> fmt::Result {
    let function = tree.field(call, &["function"]).ok_or(fmt::Error)?;
    let name = tree.string_field(function, &["name"]).ok_or(fmt::Error)?;
    let namespace = tree
        .string_field(message, &["namespace"])
        .unwrap_or_default();
    let id = tree.string_field(call, &["id"]).unwrap_or("call_prodex");
    let arguments = tree.string_field(function, &["arguments"]).unwrap_or("{}");
    output.write_str(r#"{"id":"#)?;
    output.quoted(id)?;
    write!(output, ",\"input\":{arguments},\"name\":")?;
    write_tool_name(output, namespace, name)?;
    output.write_str(r#","type":"tool_use"}"#)
}

fn write_non_tool_blocks(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    message: usize,
    wrote: &mut bool,
) -> fmt::Result {
    if let Some(content) = tree
        .string_field(message, &["content"])
        .filter(|text| !text.is_empty())
    {
        comma_if_needed(output, wrote)?;
        output.write_str(r#"{"text":"#)?;
        output.quoted(content)?;
        output.write_str(r#","type":"text"}"#)?;
    }
    if let Some(calls) = calls(tree, message) {
        for call in tree.children(calls) {
            comma_if_needed(output, wrote)?;
            write_tool_use(output, tree, message, call)?;
        }
    }
    Ok(())
}
