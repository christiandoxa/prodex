use super::ProviderUsageJsonNode;
use crate::KernelError;

const JSON_STRING: i64 = 4;
const JSON_ARRAY: i64 = 5;
const JSON_OBJECT: i64 = 6;

const REQUEST_FIELDS: [&str; 9] = [
    "input",
    "messages",
    "contents",
    "content",
    "parts",
    "prompt",
    "system",
    "instructions",
    "tools",
];

/// Estimate request input tokens from a Serde-built JSON tree or its text form.
pub fn estimate_request_tokens(
    tree: Option<(&[ProviderUsageJsonNode<'_>], &[u8])>,
    text: &str,
    body_empty: bool,
) -> Result<u64, KernelError> {
    let (nodes, raw) = tree.unwrap_or((&[], &[]));
    let has_tree = !nodes.is_empty() || !raw.is_empty();
    if body_empty {
        return if has_tree || !text.is_empty() {
            Err(KernelError::InvalidInput)
        } else {
            Ok(0)
        };
    }
    let estimate = if has_tree {
        estimate_json_tokens(nodes, raw)?
    } else {
        None
    };
    Ok(estimate.unwrap_or_else(|| text_tokens(text).max(1)))
}

/// Estimate selected text fields from a Serde-built JSON value.
pub fn estimate_json_tokens(
    nodes: &[ProviderUsageJsonNode<'_>],
    raw: &[u8],
) -> Result<Option<u64>, KernelError> {
    validate_tree(nodes, raw)?;
    if nodes[0].kind != JSON_OBJECT {
        return Ok(None);
    }

    let mut total = 0_u64;
    for field in REQUEST_FIELDS {
        let mut children =
            std::iter::successors(nodes[0].first_child, |&index| nodes[index].next_sibling);
        if let Some(index) = children.find(|&index| nodes[index].key == field) {
            total = total.saturating_add(subtree_tokens(nodes, index));
        }
    }
    Ok((total > 0).then_some(total))
}

/// Estimate tokens in already-decoded text.
pub fn estimate_text_tokens(text: &str) -> Result<u64, KernelError> {
    Ok(text_tokens(text))
}

fn text_tokens(text: &str) -> u64 {
    (text
        .chars()
        .filter(|character| !character.is_control())
        .count() as u64)
        .div_ceil(4)
}

fn validate_tree(nodes: &[ProviderUsageJsonNode<'_>], raw: &[u8]) -> Result<(), KernelError> {
    if nodes.is_empty()
        || nodes.len() > i64::MAX as usize / 80
        || raw.is_empty()
        || std::str::from_utf8(raw).is_err()
    {
        return Err(KernelError::InvalidInput);
    }
    for (index, node) in nodes.iter().enumerate() {
        if !(0..=JSON_OBJECT).contains(&node.kind)
            || node.raw_start > raw.len()
            || node.raw_length > raw.len() - node.raw_start
        {
            return Err(KernelError::InvalidInput);
        }
        match node.parent {
            None if index == 0 => {}
            Some(parent) if parent < index && nodes[parent].kind >= JSON_ARRAY => {}
            _ => return Err(KernelError::InvalidInput),
        }
        if let Some(child) = node.first_child
            && (child <= index
                || node.kind < JSON_ARRAY
                || nodes
                    .get(child)
                    .is_none_or(|child| child.parent != Some(index)))
        {
            return Err(KernelError::InvalidInput);
        }
        if let Some(sibling) = node.next_sibling
            && (index == 0
                || sibling <= index
                || nodes
                    .get(sibling)
                    .is_none_or(|sibling| sibling.parent != node.parent))
        {
            return Err(KernelError::InvalidInput);
        }
    }
    Ok(())
}

fn subtree_tokens(nodes: &[ProviderUsageJsonNode<'_>], root: usize) -> u64 {
    let mut total = 0_u64;
    let mut cursor = Some(root);
    while let Some(index) = cursor {
        let node = &nodes[index];
        if !matches!(
            node.key,
            "model"
                | "role"
                | "type"
                | "id"
                | "name"
                | "metadata"
                | "temperature"
                | "top_p"
                | "stream"
        ) {
            if node.kind == JSON_STRING {
                total = total.saturating_add(text_tokens(node.text));
            }
            if node.first_child.is_some() {
                cursor = node.first_child;
                continue;
            }
        }
        cursor = after_subtree(nodes, index, root);
    }
    total
}

fn after_subtree(
    nodes: &[ProviderUsageJsonNode<'_>],
    mut index: usize,
    root: usize,
) -> Option<usize> {
    while index != root {
        if let Some(sibling) = nodes[index].next_sibling {
            return Some(sibling);
        }
        index = nodes[index].parent?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node<'a>(
        kind: i64,
        key: &'a str,
        text: &'a str,
        parent: Option<usize>,
    ) -> ProviderUsageJsonNode<'a> {
        ProviderUsageJsonNode {
            kind,
            first_child: None,
            next_sibling: None,
            parent,
            key,
            text,
            raw_start: 0,
            raw_length: 0,
        }
    }

    #[test]
    fn request_estimator_counts_selected_text_and_validates_ignored_subtrees() {
        let mut nodes = [
            node(JSON_OBJECT, "", "", None),
            node(JSON_ARRAY, "messages", "", Some(0)),
            node(JSON_OBJECT, "", "", Some(1)),
            node(JSON_OBJECT, "metadata", "", Some(2)),
            node(JSON_STRING, "description", "ignored", Some(3)),
            node(JSON_STRING, "content", "hello", Some(2)),
            node(JSON_STRING, "instructions", "雪\u{0085}", Some(0)),
        ];
        nodes[0].first_child = Some(1);
        nodes[1].first_child = Some(2);
        nodes[1].next_sibling = Some(6);
        nodes[2].first_child = Some(3);
        nodes[3].first_child = Some(4);
        nodes[3].next_sibling = Some(5);
        let raw = r#"{"messages":[{"metadata":{"description":"ignored"},"content":"hello"}],"instructions":"雪\u0085"}"#.as_bytes();
        assert_eq!(estimate_json_tokens(&nodes, raw), Ok(Some(3)));
        assert_eq!(
            estimate_request_tokens(Some((&nodes, raw)), "", false),
            Ok(3)
        );

        nodes[4].parent = Some(2);
        assert_eq!(
            estimate_json_tokens(&nodes, raw),
            Err(KernelError::InvalidInput)
        );
        nodes[4].parent = Some(3);
        nodes[4].raw_length = raw.len() + 1;
        assert_eq!(
            estimate_json_tokens(&nodes, raw),
            Err(KernelError::InvalidInput)
        );
    }
}
