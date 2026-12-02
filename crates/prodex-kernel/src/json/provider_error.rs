use std::fmt::{self, Write};

use super::{
    JsonKind, JsonNode,
    tree::{JsonOutput, JsonTree},
};
use crate::KernelError;

mod member;
pub use member::{PROVIDER_ERROR_REJECTION_MAX_INPUT_BYTES, provider_error_rejects_member};

pub(crate) fn contains_ascii_case_insensitive(text: &str, needle: &str) -> bool {
    needle.is_empty()
        || text
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

fn depth_first(
    tree: &JsonTree<'_>,
    root: usize,
    descend: impl Fn(JsonKind) -> bool,
) -> impl Iterator<Item = usize> {
    std::iter::successors(Some(root), move |&index| {
        if descend(tree.nodes[index].kind)
            && let Some(child) = tree.nodes[index].first_child
        {
            return Some(child);
        }
        let mut index = index;
        while index != root {
            if let Some(sibling) = tree.nodes[index].next_sibling {
                return Some(sibling);
            }
            index = tree.nodes[index].parent?;
        }
        None
    })
}

pub(super) fn provider_error_message<'a>(tree: &JsonTree<'a>, root: usize) -> Option<&'a str> {
    depth_first(tree, root, |_| true).find_map(|index| {
        if !matches!(tree.nodes[index].kind, JsonKind::Object) {
            return None;
        }
        ["message", "detail", "error"].into_iter().find_map(|key| {
            tree.children(index)
                .map(|child| &tree.nodes[child])
                .filter(|child| matches!(child.kind, JsonKind::String) && child.key == key)
                .map(|child| child.text.trim())
                .find(|message| !message.is_empty())
        })
    })
}

/// Extracts normalized codes from structured fields in parsed provider errors.
/// JSON parsing and SSE framing stay with the caller.
pub fn provider_error_codes_json(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Vec<u8>, KernelError> {
    if raw.is_empty() {
        return Err(KernelError::InvalidInput);
    }
    let tree = JsonTree::new(nodes, raw)?;
    let mut output = JsonOutput::default();
    let mut render = || -> fmt::Result {
        output.write_char('[')?;
        let mut separator = "";
        for index in depth_first(&tree, 0, |_| true) {
            let node = &tree.nodes[index];
            if !matches!(node.key, "code" | "status" | "reason" | "type")
                || !node
                    .parent
                    .is_some_and(|parent| matches!(nodes[parent].kind, JsonKind::Object))
            {
                continue;
            }
            let value = match node.kind {
                JsonKind::String => node.text,
                JsonKind::Number => tree.raw_value(index),
                _ => continue,
            }
            .trim();
            if !value.is_empty() {
                output.write_str(separator)?;
                output.quoted(&value.to_ascii_lowercase())?;
                separator = ",";
            }
        }
        output.write_char(']')
    };
    render().map_err(|_| KernelError::Capacity)?;
    Ok(output.into_bytes())
}

/// Extracts the first nonblank provider error message with object-local field precedence.
pub fn provider_error_message_json(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Option<Vec<u8>>, KernelError> {
    if raw.is_empty() {
        return Err(KernelError::InvalidInput);
    }
    let tree = JsonTree::new(nodes, raw)?;
    let Some(message) = provider_error_message(&tree, 0) else {
        return Ok(None);
    };
    let mut output = JsonOutput::default();
    output.quoted(message).map_err(|_| KernelError::Capacity)?;
    Ok(Some(output.into_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_scan_skips_blank_duplicates_and_applies_field_priority() {
        let root = JsonNode {
            kind: JsonKind::Object,
            first_child: Some(1),
            next_sibling: None,
            parent: None,
            key: "",
            text: "",
            raw_start: 0,
            raw_length: 2,
        };
        let mut nodes = vec![root];
        for (index, (key, text)) in [
            ("detail", " fallback "),
            ("message", "\u{2003}\t"),
            ("message", " \u{3000}inner 🧭\0 "),
        ]
        .into_iter()
        .enumerate()
        {
            nodes.push(JsonNode {
                kind: JsonKind::String,
                first_child: None,
                next_sibling: (index < 2).then_some(index + 2),
                parent: Some(0),
                key,
                text,
                ..root
            });
        }
        assert_eq!(
            provider_error_message_json(&nodes, "{}"),
            Ok(Some("\"inner 🧭\\u0000\"".as_bytes().to_vec()))
        );
        nodes[3].kind = JsonKind::Null;
        assert_eq!(
            provider_error_message_json(&nodes, "{}"),
            Ok(Some(br#""fallback""#.to_vec()))
        );
    }
}
