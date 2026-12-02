//! Checks over decoded session JSON; no wire parsing or host fallback.
use super::{JsonKind, JsonNode, tree::JsonTree};
use crate::KernelError;

const MAX_DECODED_BYTES: usize = 64 * 1024 * 1024;

/// A session record check, or the payload-only visibility contract used by logs.
#[derive(Clone, Copy, Debug)]
pub enum SessionPromptWriteJsonCheck<'a> {
    RecordShape,
    VisibleUserMessage,
    ExactUserMessage { expected: &'a str },
    TranscriptPayloadVisible,
}

/// Classify and compare borrowed, Serde-decoded session fields.
pub fn session_prompt_write_json_check(
    nodes: &[JsonNode<'_>],
    check: SessionPromptWriteJsonCheck<'_>,
) -> Result<bool, KernelError> {
    if nodes.len() > 1_048_576
        || matches!(check, SessionPromptWriteJsonCheck::ExactUserMessage { expected } if expected.len() > MAX_DECODED_BYTES)
    {
        return Err(KernelError::InvalidInput);
    }
    let decoded_bytes = nodes.iter().try_fold(0_usize, |bytes, node| {
        bytes
            .checked_add(node.key.len())?
            .checked_add(node.text.len())
    });
    if decoded_bytes.is_none_or(|bytes| bytes > MAX_DECODED_BYTES) {
        return Err(KernelError::InvalidInput);
    }
    let tree = JsonTree::new(nodes, "")?;
    Ok(match check {
        SessionPromptWriteJsonCheck::RecordShape => record_shape(&tree),
        SessionPromptWriteJsonCheck::VisibleUserMessage => user_message_matches(&tree, None),
        SessionPromptWriteJsonCheck::ExactUserMessage { expected } => {
            user_message_matches(&tree, Some(expected))
        }
        SessionPromptWriteJsonCheck::TranscriptPayloadVisible => {
            let kinds = metadata_kinds(&tree, 0);
            // The transcript reader already identified the role when metadata is absent.
            kinds.is_none() || response_user_visible(&tree, 0, kinds)
        }
    })
}

fn record_shape(tree: &JsonTree<'_>) -> bool {
    let Some(payload) = tree.field(0, &["payload"]) else {
        return false;
    };
    match string(tree, tree.field(0, &["type"])) {
        Some("event_msg" | "response_item") => {
            string(tree, tree.field(payload, &["type"])).is_some()
        }
        Some("session_meta" | "turn_context") => {
            matches!(tree.nodes[payload].kind, JsonKind::Object)
        }
        _ => true,
    }
}

fn user_message_matches(tree: &JsonTree<'_>, expected: Option<&str>) -> bool {
    let Some(payload) = tree.field(0, &["payload"]) else {
        return false;
    };
    match string(tree, tree.field(0, &["type"])) {
        Some("event_msg") => {
            string(tree, tree.field(payload, &["type"])) == Some("user_message")
                && string(tree, tree.field(payload, &["message"]))
                    .is_some_and(|message| expected.is_none_or(|expected| message == expected))
        }
        Some("response_item") => {
            response_user_visible(tree, payload, metadata_kinds(tree, payload))
                && expected.is_none_or(|expected| response_content_matches(tree, payload, expected))
        }
        _ => false,
    }
}

fn string<'a>(tree: &JsonTree<'a>, index: Option<usize>) -> Option<&'a str> {
    let node = &tree.nodes[index?];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn metadata_kinds(tree: &JsonTree<'_>, payload: usize) -> Option<usize> {
    let metadata = tree.field(payload, &["internal_chat_message_metadata_passthrough"])?;
    tree.field(metadata, &["content_item_kinds"])
        .filter(|&kinds| matches!(tree.nodes[kinds].kind, JsonKind::Array))
}

fn response_user_visible(tree: &JsonTree<'_>, payload: usize, kinds: Option<usize>) -> bool {
    string(tree, tree.field(payload, &["type"])) == Some("message")
        && string(tree, tree.field(payload, &["role"])) == Some("user")
        && kinds.is_none_or(|kinds| {
            tree.nodes[kinds].first_child.is_some()
                && tree
                    .children(kinds)
                    .all(|item| string(tree, Some(item)) == Some("user.text"))
        })
}

fn response_content_matches(tree: &JsonTree<'_>, payload: usize, mut expected: &str) -> bool {
    let Some(content) = tree
        .field(payload, &["content"])
        .filter(|&content| matches!(tree.nodes[content].kind, JsonKind::Array))
    else {
        return false;
    };
    if tree.nodes[content].first_child.is_none() {
        return false;
    }
    for (index, item) in tree.children(content).enumerate() {
        if index > 0 {
            let Some(rest) = expected.strip_prefix('\n') else {
                return false;
            };
            expected = rest;
        }
        // A present non-string `text` blocks the `content` fallback.
        let Some(part) = string(tree, tree.field(item, &["text", "content"])) else {
            return false;
        };
        let Some(rest) = expected.strip_prefix(part) else {
            return false;
        };
        expected = rest;
    }
    expected.is_empty()
}

#[cfg(test)]
#[path = "session_prompt_write_tests.rs"]
mod tests;
