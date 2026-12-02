//! Shape-only Gemini fast-path plans; text payloads and callback arguments stay in Rust.

use crate::KernelError;

/// Borrowed JSON facts, with `None` keys denoting a non-object part.
pub struct GeminiSimplePartInput<'a> {
    pub keys: Option<&'a [&'a str]>,
    pub text_present: bool,
    pub text_is_string: bool,
    pub thought: bool,
    pub function_call_present: bool,
    pub function_call_is_object: bool,
    pub function_name: Option<&'a str>,
}

/// Ordered host actions, including rejection that must follow a callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeminiSimplePartAction {
    Reject,
    Skip,
    CheckCall,
    CheckCallThenReject,
}

/// The message-only shortcut or an ordered callback plan for the original parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeminiSimpleResponsePlan {
    MessageOnly,
    CheckParts(Vec<GeminiSimplePartAction>),
}

pub fn plan_gemini_simple_response(
    inputs: &[GeminiSimplePartInput<'_>],
) -> Result<GeminiSimpleResponsePlan, KernelError> {
    if inputs.iter().any(|part| {
        (part.keys.is_none() && (part.text_present || part.thought || part.function_call_present))
            || (part.text_is_string && !part.text_present)
            || (part.function_call_is_object && !part.function_call_present)
            || (!part.function_call_is_object
                && part.function_name.is_some_and(|name| !name.is_empty()))
    }) {
        return Err(KernelError::InvalidInput);
    }

    if inputs.iter().all(|part| {
        !part.function_call_present
            && part.keys.is_some_and(|keys| {
                if part.text_is_string {
                    only_text_keys(keys)
                } else {
                    keys.iter().all(|key| {
                        matches!(
                            *key,
                            "inlineData"
                                | "inline_data"
                                | "fileData"
                                | "file_data"
                                | "executableCode"
                                | "codeExecutionResult"
                                | "videoMetadata"
                        )
                    })
                }
            })
    }) {
        return Ok(GeminiSimpleResponsePlan::MessageOnly);
    }

    use GeminiSimplePartAction::*;
    let actions = inputs
        .iter()
        .map(|part| {
            if part.text_present && !part.thought {
                Reject
            } else if !part.function_call_is_object {
                if part.keys.is_some_and(only_text_keys) {
                    Skip
                } else {
                    Reject
                }
            } else if part.function_name.is_none_or(|name| name.trim().is_empty()) {
                Reject
            } else if part.keys.is_some_and(|keys| {
                keys.iter()
                    .all(|key| matches!(*key, "functionCall" | "thoughtSignature"))
            }) {
                CheckCall
            } else {
                CheckCallThenReject
            }
        })
        .collect();
    Ok(GeminiSimpleResponsePlan::CheckParts(actions))
}

fn only_text_keys(keys: &[&str]) -> bool {
    keys.iter().all(|key| matches!(*key, "text" | "thought"))
}

#[cfg(test)]
#[path = "gemini_simple_response_tests.rs"]
mod tests;
