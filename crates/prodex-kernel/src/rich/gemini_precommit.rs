//! Candidate decisions for an uncommitted Gemini stream.

use super::KernelError;
use super::gemini_response::{first_candidate, parts};
use super::gemini_response_media::part_has_media_or_special_text;
use crate::gemini_failure_policy::retryable_finish_reason;
use crate::gemini_internal_instruction::{sanitize_into, text_echoes};
use crate::json::tree::JsonTree;
use crate::json::{JsonKind, JsonNode};

const EMPTY_RESPONSE: &str = "gemini_empty_response";

/// Output already observed in the uncommitted upstream stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GeminiPrecommitState {
    pub visible_output: bool,
    pub reasoning_output: bool,
}

/// Whether the caller should keep buffering, commit, or retry before commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeminiPrecommitDecision<'a> {
    Continue,
    Commit,
    RetryableInvalid(&'a str),
}

/// Validated decision and resulting stream observations from one response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeminiPrecommitPlan<'a> {
    pub decision: GeminiPrecommitDecision<'a>,
    pub state: GeminiPrecommitState,
}

/// Joined SSE data and whether Serde acquired any continuing response values.
pub struct GeminiPrecommitFrame<'a> {
    pub data: &'a str,
    pub parsed_any: bool,
}

/// Classifies terminal markers and malformed frames after native JSON acquisition.
pub fn gemini_precommit_frame_decision(
    frame: GeminiPrecommitFrame<'_>,
    state: GeminiPrecommitState,
) -> Result<GeminiPrecommitDecision<'static>, KernelError> {
    if frame.data.trim() == "[DONE]" {
        return Ok(if state.visible_output || state.reasoning_output {
            GeminiPrecommitDecision::Commit
        } else {
            GeminiPrecommitDecision::RetryableInvalid(EMPTY_RESPONSE)
        });
    }
    Ok(if frame.parsed_any {
        GeminiPrecommitDecision::Continue
    } else {
        GeminiPrecommitDecision::Commit
    })
}

/// Classifies one normalized response while its upstream stream remains uncommitted.
pub fn gemini_precommit_plan<'a>(
    nodes: &[JsonNode<'a>],
    raw: &str,
    corpus: &str,
    mut state: GeminiPrecommitState,
) -> Result<GeminiPrecommitPlan<'a>, KernelError> {
    let tree = JsonTree::new(nodes, raw)?;
    let commit = |state| {
        Ok(GeminiPrecommitPlan {
            decision: GeminiPrecommitDecision::Commit,
            state,
        })
    };
    let feedback = tree.field(0, &["promptFeedback"]);
    if tree.field(0, &["error"]).is_some()
        || field_text(&tree, feedback, "blockReason")
            .is_some_and(|reason| !reason.trim().is_empty())
    {
        return commit(state);
    }

    let candidate = first_candidate(&tree, 0);
    let grounding = candidate.and_then(|index| tree.field(index, &["groundingMetadata"]));
    if grounding.is_some_and(|index| {
        ["webSearchQueries", "groundingChunks"]
            .into_iter()
            .any(|key| {
                tree.field(index, &[key]).is_some_and(|index| {
                    let node = &tree.nodes[index];
                    matches!(node.kind, JsonKind::Array) && node.first_child.is_some()
                })
            })
    }) {
        state.visible_output = true;
        return commit(state);
    }

    let mut scratch = Vec::new();
    for part in parts(&tree, 0)
        .into_iter()
        .flat_map(|parts| tree.children(parts))
    {
        if !matches!(tree.nodes[part].kind, JsonKind::Object) {
            return Err(KernelError::InvalidInput);
        }
        if tree.field(part, &["functionCall"]).is_some()
            || part_has_media_or_special_text(&tree, part)
        {
            state.visible_output = true;
            break;
        }
        let Some(text) = field_text(&tree, Some(part), "text").filter(|text| !text.is_empty())
        else {
            continue;
        };
        if tree
            .field(part, &["thought"])
            .is_some_and(|index| matches!(tree.nodes[index].kind, JsonKind::True))
        {
            state.reasoning_output = true;
            continue;
        }
        if scratch.len() < text.len() {
            scratch
                .try_reserve_exact(text.len() - scratch.len())
                .map_err(|_| KernelError::Capacity)?;
            scratch.resize(text.len(), 0);
        }
        if sanitize_into(text, &mut scratch)?.is_some() && !text_echoes(text, corpus)? {
            state.visible_output = true;
            break;
        }
    }

    if state.visible_output {
        return commit(state);
    }
    let reason = candidate
        .and_then(|index| tree.field(index, &["finishReason"]))
        .map(|index| &nodes[index])
        .filter(|node| matches!(node.kind, JsonKind::String) && !node.text.trim().is_empty())
        .map(|node| node.text);
    let decision = match reason {
        Some(reason) if retryable_finish_reason(reason) => {
            GeminiPrecommitDecision::RetryableInvalid(reason)
        }
        Some("STOP") if !state.reasoning_output => {
            GeminiPrecommitDecision::RetryableInvalid(EMPTY_RESPONSE)
        }
        Some(_) => GeminiPrecommitDecision::Commit,
        None => GeminiPrecommitDecision::Continue,
    };
    Ok(GeminiPrecommitPlan { decision, state })
}

fn field_text<'a>(tree: &JsonTree<'a>, parent: Option<usize>, key: &str) -> Option<&'a str> {
    let node = &tree.nodes[tree.field(parent?, &[key])?];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

#[cfg(test)]
#[path = "gemini_precommit_tests.rs"]
mod tests;
