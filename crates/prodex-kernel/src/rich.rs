//! Shared typed planners and transforms for providers and runtime policy.

use crate::{KernelError, KernelIssue};

mod provider_sse_data;
pub use provider_sse_data::provider_sse_data_lines;

mod routing;
pub use routing::{
    RuntimeProviderRoutePlan, RuntimeProxyPathPlan, runtime_provider_route_plan,
    runtime_proxy_escape_dot_segments, runtime_proxy_mount_path, runtime_proxy_path_plan,
};
mod anthropic_messages;
pub use anthropic_messages::{
    AnthropicResponseBlock, AnthropicResponseBlockClassificationError,
    AnthropicResponseBlockClassificationInput, AnthropicResponseBlockKind, AnthropicResponsePlan,
    AnthropicResponsePlanItem, AnthropicResponsePlanKind, plan_anthropic_response_blocks,
};
mod provider_binding_identity;
pub use provider_binding_identity::{
    ProviderBindingIdentityInputPlan, provider_binding_identity_digest_is_public,
    provider_binding_identity_inputs,
};
mod provider_error;
pub use provider_error::{classify_native_event_error, provider_error_classify};
#[path = "rich/anthropic_request.rs"]
mod anthropic_request;
pub use anthropic_request::{
    AnthropicRequestKernelInput, AnthropicRequestKernelOperation, anthropic_request_kernel,
};
mod fallback;
pub use fallback::{
    PREVIOUS_RESPONSE_ERROR_CLASS_INVALID_ID, PREVIOUS_RESPONSE_ERROR_CLASS_NONE,
    PREVIOUS_RESPONSE_ERROR_CLASS_NOT_FOUND, PREVIOUS_RESPONSE_ERROR_CLASS_TOOL_CONTEXT,
    PREVIOUS_RESPONSE_ERROR_MODE_STRUCTURED, PREVIOUS_RESPONSE_ERROR_MODE_TEXT,
    PreviousResponseJsonObjectFields, PreviousResponseJsonOperation, PreviousResponseJsonSelection,
    PreviousResponseJsonTextField, PreviousResponsePlan, PreviousResponsePlanInput,
    RATE_LIMIT_HEADER_CLASS_NONE, RATE_LIMIT_HEADER_CLASS_QUOTA, RATE_LIMIT_HEADER_CLASS_RATE,
    RUNTIME_ERROR_MODE_CODE_OVERLOAD, RUNTIME_ERROR_MODE_CODE_QUOTA, RUNTIME_ERROR_MODE_CODE_RATE,
    RUNTIME_ERROR_MODE_HTTP, RUNTIME_ERROR_MODE_JSON_OVERLOAD, RUNTIME_ERROR_MODE_JSON_PROFILE,
    RUNTIME_ERROR_MODE_JSON_QUOTA, RUNTIME_ERROR_MODE_JSON_RATE, RUNTIME_ERROR_MODE_STREAM,
    RUNTIME_ERROR_MODE_TEXT_AUTHORITATIVE_QUOTA, RUNTIME_ERROR_MODE_TEXT_OVERLOAD,
    RUNTIME_ERROR_MODE_TEXT_PROFILE, RUNTIME_ERROR_MODE_TEXT_QUOTA, RUNTIME_ERROR_MODE_TEXT_RATE,
    RUNTIME_ERROR_MODE_TEXT_WORKSPACE, RUNTIME_ERROR_SESSION_USAGE_LIMIT_MAX_BYTES,
    RUNTIME_RETRY_AFTER_MODE_DURATION_MILLIS, RUNTIME_RETRY_AFTER_MODE_DURATION_SECONDS,
    RUNTIME_RETRY_AFTER_MODE_HEADER_SECONDS, RUNTIME_RETRY_AFTER_TEXT_HEADER,
    RUNTIME_RETRY_AFTER_TEXT_MESSAGE, RuntimeUsageLimitInputFormat, previous_response_error_class,
    previous_response_json_search, previous_response_plan, previous_response_text_message_span,
    rate_limit_header_class, rate_limit_header_nonempty, runtime_retry_after_millis,
    runtime_retry_after_text_millis, runtime_session_usage_limit_marker,
};
mod catalog;
pub use catalog::{
    CatalogChoice, CatalogChoicesPlan, CatalogConfigurationInput, CatalogConfigurationPlan,
    CatalogModel, CatalogPlanModel, CatalogPlanRole, CatalogPlannedModel, CatalogReasoningModel,
    CatalogReasoningPlan, ascii_casefold_contains, ascii_casefold_ends_with,
    ascii_casefold_equal_exact, ascii_casefold_find, ascii_casefold_starts_with, merge_catalog_ids,
    plan_catalog_choices, plan_catalog_configuration, plan_dynamic_catalog, resolve_catalog_model,
    resolve_catalog_model_exact, resolve_catalog_reasoning,
};
#[path = "rich/gemini_precommit.rs"]
mod gemini_precommit;
mod gemini_simple_response;
pub use gemini_precommit::{
    GeminiPrecommitDecision, GeminiPrecommitFrame, GeminiPrecommitPlan, GeminiPrecommitState,
    gemini_precommit_frame_decision, gemini_precommit_plan,
};
#[path = "rich/gemini_sse_state.rs"]
mod gemini_sse_state;
pub use gemini_simple_response::{
    GeminiSimplePartAction, GeminiSimplePartInput, GeminiSimpleResponsePlan,
    plan_gemini_simple_response,
};
pub use gemini_sse_state::{
    GEMINI_RESPONSE_PART_BATCH_MAX, GeminiCompletionGuardrailAction, GeminiResponsePartInput,
    GeminiResponsePartsPlan, plan_gemini_completion_guardrail, plan_gemini_once_event,
    plan_gemini_response_part, plan_gemini_response_parts,
};
#[path = "rich/gemini_response.rs"]
mod gemini_response;
#[path = "rich/response_items.rs"]
mod response_items;
pub use gemini_response::{
    GEMINI_BUFFERED_RESPONSE_MAX_INPUT_BYTES, GEMINI_CHAT_ASSISTANT_MAX_INPUT_BYTES,
    GeminiBufferedResponseError, GeminiChatAssistantResponseOperation, GeminiResponseKernelInput,
    GeminiResponseKernelOperation, gemini_buffered_response_kernel,
    gemini_chat_assistant_response_kernel, gemini_response_conformance_preserves_response_ids,
    gemini_response_kernel, gemini_response_normalize_response_envelope,
};
#[path = "rich/gemini_response_media.rs"]
mod gemini_response_media;
pub use gemini_response_media::{
    GEMINI_MEDIA_REQUEST_SLOTS, GeminiMediaField, GeminiMediaRequestOperation, GeminiMediaSelected,
    GeminiMediaSelectedKind, GeminiMediaUserRow, GeminiResponseMediaOperation,
    gemini_media_append_user_target, gemini_media_data_url_parts, gemini_media_request_selection,
    gemini_response_media, gemini_response_media_mime_for_uri, gemini_response_media_mime_is_text,
};
#[path = "rich/gemini_compact_snippet.rs"]
mod gemini_compact_snippet;
pub use gemini_compact_snippet::{
    GeminiCompactSnippetInput, format_gemini_compact_snippet, format_gemini_local_compact_summary,
    format_gemini_semantic_continuation_summary, plan_gemini_semantic_compact_indices,
    truncate_gemini_compact_utf8, truncate_gemini_compact_utf8_edges,
};
#[path = "rich/gemini_compact_text.rs"]
mod gemini_compact_text;
pub use gemini_compact_text::extract_gemini_compact_text;
#[path = "rich/gemini_compact_rewrite.rs"]
mod gemini_compact_rewrite;
pub use gemini_compact_rewrite::{
    GeminiCompactErrorReason, gemini_compact_error_reason, gemini_compact_request_json,
    gemini_compact_response_body, gemini_compact_summary_json,
};
#[path = "rich/gemini_config.rs"]
mod gemini_config;
pub use gemini_config::{
    GeminiConfigKernelInput, GeminiConfigKernelOperation, gemini_config_kernel,
};
#[path = "rich/deepseek.rs"]
mod deepseek;
pub use deepseek::{
    DEEPSEEK_KERNEL_MAX_BYTES, DEEPSEEK_LARGE_RESPONSE_KERNEL_MAX_BYTES, DeepSeekKernelInput,
    DeepSeekKernelOperation, DeepSeekReplayItemAction, DeepSeekReplayItemFacts,
    DeepSeekReplayItemKind, DeepSeekRequestPolicyOperation, DeepSeekRequestPolicyPlan,
    deepseek_input_item_issue_message, deepseek_kernel, deepseek_replay_item_action,
    deepseek_replay_item_kind, deepseek_request_issue_message, deepseek_request_policy,
    deepseek_responses_request_transform, deepseek_tool_shape_issue_message,
};
#[path = "rich/deepseek/request_diagnostic.rs"]
mod deepseek_request_diagnostic;
pub use deepseek_request_diagnostic::deepseek_request_diagnostic;
#[path = "rich/openai_compat.rs"]
mod openai_compat;
pub use openai_compat::{
    OpenAiCompatError, OpenAiCompatKernelOperation, OpenAiCompatMessageInput,
    OpenAiCompatMessageKind, OpenAiCompatParameter, OpenAiCompatSseEnvelope,
    OpenAiCompatStreamInput, OpenAiCompatStreamKind, OpenAiCompatValidationInput,
    openai_compat_output_text, openai_compat_request_message, openai_compat_response_usage,
    openai_compat_rtk_arguments, openai_compat_split_tool_name, openai_compat_sse_envelope,
    openai_compat_stream_event, openai_compat_supported_params, openai_compat_validate_request,
};
#[path = "rich/kiro.rs"]
mod kiro;
pub use kiro::{
    KIRO_RESPONSE_MAX_BYTES, KiroChatResponseInputPlan, KiroChatRewrite, KiroChatRewriteIssue,
    KiroKernelInput, KiroKernelOperation, KiroRequestValidationMode, KiroRequestValidationPlan,
    kiro_anthropic_sse_body, kiro_chat_response_input_plan, kiro_kernel,
    kiro_rewrite_anthropic_response_json, kiro_rewrite_chat_request_json,
    kiro_rewrite_chat_response_json, kiro_strip_external_tool_controls_json,
    kiro_validate_request_json,
};
#[path = "rich/smart_context_normalization.rs"]
mod smart_context_normalization;
pub use smart_context_normalization::{
    SmartContextCapsuleInput, SmartContextCapsulePlan, SmartContextNormalizationMode,
    SmartContextStaticPayloadItem, canonicalize_smart_context_static_text,
    normalize_smart_context_volatile, plan_smart_context_capsules, smart_context_budget_tier,
    smart_context_memory_capsule_token_budget, smart_context_scope_digest_text,
    smart_context_scope_parse, smart_context_scope_preimage, smart_context_static_bounded_id,
    smart_context_static_bounded_text, smart_context_static_context_noise_line,
    smart_context_static_digest_text, smart_context_static_overflow_accumulate,
    smart_context_static_overflow_preimage, smart_context_static_prompt_payload,
    smart_context_static_truncation_line,
};

#[path = "rich/super_expose.rs"]
mod super_expose;
pub use super_expose::*;

fn issue(domain: i64, kind: i64, field: i64, index: i64, offset: i64, length: i64) -> KernelError {
    KernelError::Structured(KernelIssue {
        domain,
        kind,
        field,
        object_index: index,
        byte_offset: offset,
        byte_length: length,
        expected: 0,
    })
}

pub fn rich_self_test() -> bool {
    let catalog = [
        CatalogModel {
            id: "alpha",
            aliases: &["a"],
        },
        CatalogModel {
            id: "beta",
            aliases: &["b"],
        },
    ];
    let catalog = plan_catalog_choices(&catalog, &["gamma"], Some("b")).is_ok_and(|value| {
        value
            == [
                CatalogChoice::ProviderDefault,
                CatalogChoice::Catalog(0),
                CatalogChoice::Catalog(1),
                CatalogChoice::Configured(0),
                CatalogChoice::Custom,
            ]
    });
    let reasoning_models = [CatalogReasoningModel {
        id: "gpt-5.6-luna",
        aliases: &["luna"],
        efforts: Some(&["none", "low", "medium", "max"]),
        default_effort: Some("medium"),
    }];
    let reasoning = resolve_catalog_reasoning(&reasoning_models, Some("luna"), None, None)
        .is_ok_and(|value| value.selected_effort.as_deref() == Some("medium"));
    let deepseek = deepseek_kernel(DeepSeekKernelInput::new(
        DeepSeekKernelOperation::UserMessage,
    ))
    .is_ok_and(|value| value == br#"{"role":"user","content":""}"#);
    let kiro = {
        let mut input = KiroKernelInput::new(KiroKernelOperation::RequestBody);
        input.model = Some("kiro");
        input.input = Some("[]");
        kiro_kernel(input).is_ok_and(|value| value == br#"{"model":"kiro","input":[]}"#)
    };
    catalog && reasoning && deepseek && kiro
}

#[cfg(test)]
#[path = "rich_tests.rs"]
mod tests;
