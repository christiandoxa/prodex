//! Gemini response-shape bridge helpers.

mod simple;
mod status;
mod tool_calls;

pub use self::simple::gemini_provider_core_simple_response;
pub use self::status::{
    gemini_provider_core_finish_reason, gemini_provider_core_finish_reason_failure,
    gemini_provider_core_finish_reason_incomplete,
    gemini_provider_core_finish_reason_retryable_invalid,
    gemini_provider_core_prompt_feedback_failure,
    gemini_provider_core_response_terminal_without_history,
};
pub use self::tool_calls::{
    gemini_provider_core_chat_assistant_tool_call_item,
    gemini_provider_core_custom_tool_input_from_arguments,
    gemini_provider_core_preserve_tool_call_signatures,
    gemini_provider_core_response_tool_call_added_item,
    gemini_provider_core_response_tool_call_item, gemini_provider_core_response_tool_call_raw_item,
};

pub use crate::translators::{
    gemini_chat_assistant_messages_from_generate_value as gemini_provider_core_chat_assistant_messages,
    gemini_citation_text as gemini_provider_core_citation_text,
    gemini_image_generation_call_item_from_part as gemini_provider_core_image_generation_call_item_from_part,
    gemini_media_content_item_from_part as gemini_provider_core_media_content_item_from_part,
    gemini_normalized_response_value as gemini_provider_core_normalized_response_value,
    gemini_response_metadata as gemini_provider_core_response_metadata,
    gemini_responses_usage as gemini_provider_core_responses_usage,
    gemini_runtime_responses_value_from_generate_value as gemini_provider_core_runtime_responses_value,
    gemini_runtime_responses_value_from_generate_value_with_fallback_ids as gemini_provider_core_runtime_responses_value_with_fallback_ids,
    gemini_text_from_special_part as gemini_provider_core_text_from_special_part,
    gemini_web_search_call_from_grounding as gemini_provider_core_web_search_call_from_grounding,
};
use crate::{ProviderTransformResult, provider_core_rewritten_json_value};

pub fn gemini_provider_core_buffered_responses_value(
    value: &serde_json::Value,
    request_id: u64,
    translated: Option<&ProviderTransformResult>,
    blocked_tool_call_message: impl FnMut(&str, &serde_json::Value) -> Option<String>,
) -> serde_json::Value {
    gemini_provider_core_buffered_responses_value_with_fallback_ids(
        value,
        translated,
        blocked_tool_call_message,
        || format!("resp_gemini_{request_id}"),
        |index| format!("call_gemini_{request_id}_{index}"),
    )
}

pub fn gemini_provider_core_buffered_responses_value_with_fallback_ids(
    value: &serde_json::Value,
    translated: Option<&ProviderTransformResult>,
    mut blocked_tool_call_message: impl FnMut(&str, &serde_json::Value) -> Option<String>,
    fallback_response_id: impl FnOnce() -> String,
    fallback_call_id: impl FnMut(usize) -> String,
) -> serde_json::Value {
    let value = gemini_provider_core_normalized_response_value(value);
    let created_at = crate::provider_core_chat_compatible_created_at();
    let mut response = translated
        .filter(|_| {
            gemini_provider_core_conformance_preserves_response_ids(value.as_ref())
                && gemini_provider_core_simple_response(value.as_ref(), |name, args| {
                    blocked_tool_call_message(name, args)
                })
        })
        .and_then(|result| provider_core_rewritten_json_value(Some(result)))
        .unwrap_or_else(|| {
            gemini_provider_core_runtime_responses_value_with_fallback_ids(
                value.as_ref(),
                created_at,
                crate::PRODEX_GEMINI_DEFAULT_MODEL,
                |name, args| blocked_tool_call_message(name, args),
                fallback_response_id,
                fallback_call_id,
            )
        });
    if response.get("created_at").is_none() {
        response["created_at"] = serde_json::Value::Number(serde_json::Number::from(created_at));
    }
    response
}

fn gemini_provider_core_conformance_preserves_response_ids(value: &serde_json::Value) -> bool {
    let Ok(raw) = serde_json::to_string(value) else {
        return false;
    };
    prodex_kernel::rich::gemini_response_conformance_preserves_response_ids(&raw).unwrap_or(false)
}
