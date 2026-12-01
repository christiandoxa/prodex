//! Kiro remote compact request and summary adapters.

use serde_json::{Value, json};

const KIRO_COMPACT_MAX_BYTES: usize = 4 * 1024 * 1024;
const KIRO_COMPACT_PARSE_ERROR: &str = "failed to parse Kiro compact request JSON";
const KIRO_COMPACT_OBJECT_ERROR: &str = "Kiro compact request must be a JSON object";
const KIRO_COMPACT_INPUT_ERROR: &str = "Kiro compact request must contain an input array";
const KIRO_COMPACT_OUTPUT_ERROR: &str = "Kiro compact response is missing output";
const KIRO_COMPACT_SUMMARY_ERROR: &str = "Kiro compact response returned no summary text";

pub fn kiro_provider_core_semantic_compact_instructions() -> &'static str {
    "Compact the supplied coding-agent transcript into one durable continuation summary. Preserve the user's goals, repository instructions, decisions, files changed, exact identifiers, commands and test results, unresolved failures, current worktree state, and the next concrete steps. Remove redundant narration and obsolete intermediate reasoning. Do not call tools. Return only the continuation summary, with no preamble or completion claim."
}

pub fn kiro_provider_core_semantic_compact_request_body(body: &[u8]) -> Result<Vec<u8>, String> {
    let mut value = serde_json::from_slice::<Value>(body)
        .map_err(|error| format!("{KIRO_COMPACT_PARSE_ERROR}: {error}"))?;
    let canonical = serde_json::to_vec(&value)
        .map_err(|error| format!("failed to serialize Kiro compact request: {error}"))?;
    if canonical.len() > KIRO_COMPACT_MAX_BYTES {
        return Err(KIRO_COMPACT_PARSE_ERROR.to_owned());
    }
    let object = value.as_object_mut().ok_or(KIRO_COMPACT_OBJECT_ERROR)?;
    let input = object
        .get_mut("input")
        .and_then(Value::as_array_mut)
        .ok_or(KIRO_COMPACT_INPUT_ERROR)?;
    input.push(json!({
        "type": "message",
        "role": "user",
        "content": [{
            "type": "input_text",
            "text": kiro_provider_core_semantic_compact_instructions(),
        }],
    }));
    for name in [
        "include",
        "previous_response_id",
        "prompt_cache_key",
        "text",
        "tool_choice",
        "tools",
    ] {
        object.remove(name);
    }
    object.insert("stream".to_owned(), Value::Bool(false));
    object.insert("store".to_owned(), Value::Bool(false));
    serde_json::to_vec(&value)
        .map_err(|error| format!("failed to serialize Kiro compact request: {error}"))
}

pub fn kiro_provider_core_compact_summary_from_response(
    response: &Value,
) -> Result<String, String> {
    let canonical = serde_json::to_vec(response)
        .map_err(|_| "failed to serialize Kiro compact response JSON".to_owned())?;
    if canonical.len() > KIRO_COMPACT_MAX_BYTES {
        return Err(KIRO_COMPACT_SUMMARY_ERROR.to_owned());
    }
    let output = response
        .get("output")
        .and_then(Value::as_array)
        .ok_or(KIRO_COMPACT_OUTPUT_ERROR)?;
    let text = output
        .iter()
        .find(|item| item.get("type").and_then(Value::as_str) == Some("message"))
        .and_then(|message| message.get("content"))
        .and_then(Value::as_array)
        .and_then(|content| {
            content
                .iter()
                .find_map(|item| item.get("text").and_then(Value::as_str))
        })
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or(KIRO_COMPACT_SUMMARY_ERROR)?;
    Ok(text.to_owned())
}
