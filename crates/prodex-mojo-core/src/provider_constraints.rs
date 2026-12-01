mod bridge_metadata;
pub use bridge_metadata::{
    provider_bridge_chat_compatible_adapter_label, provider_bridge_function_tool_name_max_bytes,
    provider_bridge_native_passthrough, provider_bridge_rate_limit_header_label,
    provider_bridge_rate_limit_header_prefix, provider_capability_status_label,
    provider_endpoint_label, provider_id_label, provider_wire_format_label,
};

mod scalar_policy;

pub use scalar_policy::{
    ProviderReasoningEffortClass, provider_boolean_token, provider_copilot_prompt_token_limit,
    provider_reasoning_effort_class, provider_reasoning_effort_label,
};

mod quota_headers;
pub use quota_headers::{
    provider_quota_clean_header, provider_quota_duration_reset_epoch,
    provider_quota_duration_seconds, provider_quota_gemini_used_percent, provider_quota_limit_id,
    provider_quota_model_label, provider_quota_numeric_reset_epoch,
    provider_quota_openai_used_percent,
};
mod gemini_bridge_request;
mod gemini_request;
mod gemini_request_content;
mod gemini_retry_policy;
mod gemini_signature_choice;
mod gemini_sse_tool_call_index;

pub use crate::gemini_failure_policy::{GeminiFailureOperation, gemini_failure_policy};
pub use gemini_bridge_request::{
    GeminiBridgeRequestKernelInput, GeminiBridgeRequestOperation, gemini_bridge_request_kernel,
    gemini_builtin_tool_positions,
};
pub use gemini_request::{
    GEMINI_REQUEST_FIELD_PLAN_MAX_FIELDS, GeminiRequestField, GeminiRequestFieldTarget,
    gemini_request_field_plan,
};
pub use gemini_request_content::{
    GeminiFunctionToolSource, GeminiRequestContentKernelInput, GeminiRequestContentOperation,
    gemini_function_tool_source, gemini_request_content_kernel,
};
pub use gemini_retry_policy::{
    inline_threshold_ms as gemini_retry_inline_threshold_ms,
    invalid_stream_retry_delay_ms as gemini_invalid_stream_retry_delay_ms,
    retry_delay_ms as gemini_retry_delay_ms, should_inline as gemini_should_inline_retry,
};
pub use gemini_signature_choice::{GeminiSignatureCandidate, gemini_signature_choice};
pub use gemini_sse_tool_call_index::{
    GeminiToolCallIndexBinding, GeminiToolCallIndexRecord, gemini_sse_pending_tool_positions,
    gemini_tool_call_index, gemini_tool_response_part_order,
};

pub fn self_test() -> bool {
    gemini_request_field_plan(0, 0, 0).is_ok_and(|fields| fields.is_empty())
        && provider_reasoning_effort_class(" XHIGH ")
            .is_ok_and(|value| value == ProviderReasoningEffortClass::XHigh)
        && provider_copilot_prompt_token_limit(" GPT-5.4 ")
            .is_ok_and(|value| value == Some(922_000))
        && provider_precommit_openai_credential_retry(401, false, false, true)
            .is_ok_and(|retry| retry)
}

#[cfg(test)]
#[path = "provider_constraints/scalar_policy_tests.rs"]
mod scalar_policy_tests;

mod precommit;
pub use precommit::{
    ProviderPrecommitHealthAction, ProviderPrecommitLiveProgress, ProviderPrecommitMetricClass,
    ProviderPrecommitSseAction, provider_precommit_buffered_fallback_class,
    provider_precommit_health_action, provider_precommit_live_fallback_class,
    provider_precommit_metric_class, provider_precommit_native_first_should_prefetch,
    provider_precommit_openai_credential_retry, provider_precommit_should_prefetch,
    provider_precommit_sse_action,
};
