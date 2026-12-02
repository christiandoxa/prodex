use std::fmt::{self, Write};

use super::{
    GeminiGuardrailJsonOperation, gemini_command_output_only, gemini_extract_command_output,
    gemini_process_exited_zero, gemini_required_exact_output_command, gemini_success_claim,
    gemini_tool_text_has_failure, gemini_verification_marker,
};
use crate::KernelError;
use crate::json::tree::{JsonOutput, JsonTree};
use crate::json::{JsonKind, JsonNode};

fn collect_payload(
    tree: &JsonTree<'_>,
    root: Option<usize>,
    output: &mut String,
) -> Result<(), KernelError> {
    let Some(root) = root else {
        return Ok(());
    };
    let mut cursor = root;
    loop {
        let node = &tree.nodes[cursor];
        let child = match node.kind {
            JsonKind::Array => node.first_child,
            JsonKind::Object => tree.field(cursor, &["output", "content", "text"]),
            JsonKind::String => {
                output
                    .try_reserve(node.text.len() + usize::from(!output.is_empty()))
                    .map_err(|_| KernelError::Capacity)?;
                if !output.is_empty() {
                    output.push('\n');
                }
                output.push_str(node.text);
                None
            }
            JsonKind::Null | JsonKind::False | JsonKind::True | JsonKind::Number => None,
        };
        if let Some(child) = child {
            cursor = child;
            continue;
        }

        // Object fields consume the first present key. Only array children have
        // payload siblings, and following parent links keeps traversal iterative.
        loop {
            if cursor == root {
                return Ok(());
            }
            let node = &tree.nodes[cursor];
            let parent = node.parent.ok_or(KernelError::InvalidInput)?;
            if matches!(tree.nodes[parent].kind, JsonKind::Array)
                && let Some(sibling) = node.next_sibling
            {
                cursor = sibling;
                break;
            }
            cursor = parent;
        }
    }
}

fn string_field<'a>(tree: &JsonTree<'a>, object: usize, key: &str) -> Option<&'a str> {
    let node = &tree.nodes[tree.field(object, &[key])?];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn has_role(tree: &JsonTree<'_>, message: usize, role: &str) -> bool {
    string_field(tree, message, "role") == Some(role)
}

fn latest_user(tree: &JsonTree<'_>, messages: usize) -> Option<(usize, usize)> {
    tree.children(messages)
        .enumerate()
        .filter(|&(_, message)| has_role(tree, message, "user"))
        .last()
}

fn unverified_claim(tree: &JsonTree<'_>, messages: usize, text: &str) -> Result<bool, KernelError> {
    if !gemini_success_claim(text)? {
        return Ok(false);
    }
    // A history without a user treats its first entry as preceding the current turn.
    let start = latest_user(tree, messages).map_or(1, |(index, _)| index + 1);
    let mut payload = String::new();
    let mut previous_failed = false;
    let mut last_failed = false;
    let mut last_failed_without_exit = false;
    let mut last_verified = false;
    for message in tree.children(messages).skip(start) {
        if !has_role(tree, message, "tool") {
            continue;
        }
        payload.clear();
        collect_payload(
            tree,
            tree.field(message, &["output", "content"]),
            &mut payload,
        )?;
        if payload.trim().is_empty() {
            continue;
        }
        previous_failed = last_failed_without_exit;
        last_failed = gemini_tool_text_has_failure(&payload)?;
        last_failed_without_exit = last_failed && !gemini_process_exited_zero(&payload)?;
        last_verified = gemini_verification_marker(&payload)?;
    }
    Ok(last_failed || !last_verified || previous_failed)
}

fn write_index(output: &mut JsonOutput, message: Option<(usize, usize)>) -> fmt::Result {
    match message {
        Some((index, _)) => write!(output, "{index}"),
        None => output.write_str("null"),
    }
}

fn write_text(output: &mut JsonOutput, text: Option<&str>) -> fmt::Result {
    match text {
        Some(text) => output.quoted(text),
        None => output.write_str("null"),
    }
}

fn exact_output_selection(tree: &JsonTree<'_>, messages: usize) -> Result<Vec<u8>, KernelError> {
    let user = latest_user(tree, messages);
    let mut payload = String::new();
    collect_payload(
        tree,
        user.and_then(|(_, message)| tree.field(message, &["content"])),
        &mut payload,
    )?;
    let requested = gemini_command_output_only(&payload)?;
    let required = if requested {
        gemini_required_exact_output_command(&payload)?
    } else {
        None
    };
    let tool = user.filter(|_| requested).and_then(|(index, _)| {
        tree.children(messages)
            .enumerate()
            .skip(index + 1)
            .filter(|&(_, message)| has_role(tree, message, "tool"))
            .last()
    });

    let mut output = JsonOutput::default();
    write!(output, "[{requested},")
        .and_then(|()| write_index(&mut output, user))
        .and_then(|()| output.write_char(','))
        .and_then(|()| write_index(&mut output, tool))
        .and_then(|()| output.write_char(','))
        .and_then(|()| write_text(&mut output, required))
        .and_then(|()| output.write_char(','))
        .map_err(|_| KernelError::Capacity)?;

    payload.clear();
    collect_payload(
        tree,
        tool.and_then(|(_, message)| tree.field(message, &["output", "content"])),
        &mut payload,
    )?;
    write_text(&mut output, gemini_extract_command_output(&payload)?)
        .and_then(|()| output.write_char(']'))
        .map_err(|_| KernelError::Capacity)?;
    Ok(output.into_bytes())
}

fn messages(tree: &JsonTree<'_>) -> Result<usize, KernelError> {
    tree.field(0, &["messages"])
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Array))
        .ok_or(KernelError::InvalidInput)
}

/// Project payload text or verification evidence from a caller-acquired JSON tree.
pub fn gemini_guardrail_json(
    nodes: &[JsonNode<'_>],
    raw: &str,
    operation: GeminiGuardrailJsonOperation,
) -> Result<Vec<u8>, KernelError> {
    let tree = JsonTree::new(nodes, raw)?;
    if !matches!(nodes[0].kind, JsonKind::Object) {
        return Err(KernelError::InvalidInput);
    }
    nodes
        .iter()
        .try_fold(nodes.len(), |bytes, node| {
            bytes.checked_add(node.text.len())
        })
        .filter(|&bytes| i64::try_from(bytes).is_ok())
        .ok_or(KernelError::InvalidInput)?;

    match operation {
        GeminiGuardrailJsonOperation::PayloadText => {
            let prefix = string_field(&tree, 0, "prefix").ok_or(KernelError::InvalidInput)?;
            let mut payload = String::new();
            payload
                .try_reserve_exact(prefix.len())
                .map_err(|_| KernelError::Capacity)?;
            payload.push_str(prefix);
            collect_payload(&tree, tree.field(0, &["value"]), &mut payload)?;
            let mut output = JsonOutput::default();
            output.quoted(&payload).map_err(|_| KernelError::Capacity)?;
            Ok(output.into_bytes())
        }
        GeminiGuardrailJsonOperation::UnverifiedSuccessClaim => {
            let text = string_field(&tree, 0, "text").ok_or(KernelError::InvalidInput)?;
            if unverified_claim(&tree, messages(&tree)?, text)? {
                Ok(b"true".to_vec())
            } else {
                Ok(b"false".to_vec())
            }
        }
        GeminiGuardrailJsonOperation::ExactOutputSelection => {
            exact_output_selection(&tree, messages(&tree)?)
        }
    }
}
