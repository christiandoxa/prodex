use super::{
    JsonKind, JsonNode,
    tree::{JsonOutput, JsonTree},
};
use crate::MojoError;

pub(super) fn provider_error_message<'a>(tree: &JsonTree<'a>, root: usize) -> Option<&'a str> {
    let mut index = root;
    loop {
        let current = &tree.nodes[index];
        if matches!(current.kind, JsonKind::Object)
            && let Some(message) = ["message", "detail", "error"].into_iter().find_map(|key| {
                tree.children(index)
                    .map(|child| &tree.nodes[child])
                    .filter(|child| matches!(child.kind, JsonKind::String) && child.key == key)
                    .map(|child| child.text.trim())
                    .find(|message| !message.is_empty())
            })
        {
            return Some(message);
        }
        if let Some(child) = current.first_child {
            index = child;
            continue;
        }
        while index != root && tree.nodes[index].next_sibling.is_none() {
            index = tree.nodes[index].parent?;
        }
        if index == root {
            return None;
        }
        index = tree.nodes[index].next_sibling?;
    }
}

/// Extracts the first nonblank provider error message with object-local field precedence.
pub fn provider_error_message_json(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Option<Vec<u8>>, MojoError> {
    if raw.is_empty() {
        return Err(MojoError::InvalidInput);
    }
    let tree = JsonTree::new(nodes, raw)?;
    let Some(message) = provider_error_message(&tree, 0) else {
        return Ok(None);
    };
    let mut output = JsonOutput::default();
    output.quoted(message).map_err(|_| MojoError::Capacity)?;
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
