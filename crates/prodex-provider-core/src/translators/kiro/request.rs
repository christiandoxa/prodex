//! Kiro provider request rewriting and Chat Completions compatibility helpers.

#[path = "request/messages.rs"]
mod messages;
#[cfg(test)]
#[path = "request/semantics_tests.rs"]
mod semantics_tests;

pub use messages::{
    kiro_provider_core_prompt_from_chat_messages,
    kiro_provider_core_responses_items_from_chat_message,
    kiro_provider_core_tool_choice_from_legacy_chat_function_call,
    kiro_provider_core_tool_from_legacy_chat_function,
};
use serde_json::Value;

use prodex_kernel::rich::{
    KiroChatRewriteIssue, KiroKernelInput, KiroKernelOperation, KiroRequestValidationMode,
    KiroRequestValidationPlan, kiro_kernel, kiro_rewrite_chat_request_json,
    kiro_validate_request_json,
};

use crate::{
    deepseek_provider_core_reject_beta_completion_fields,
    deepseek_provider_core_reject_unsupported_request_fields,
    deepseek_provider_core_validate_reasoning_shape,
    deepseek_provider_core_validate_supported_input_item,
    provider_core_chat_compatible_validate_top_level_request_shape,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KiroProviderCoreRequestError {
    pub message: String,
    pub code: String,
}

impl KiroProviderCoreRequestError {
    fn new(message: impl Into<String>, code: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: code.into(),
        }
    }
}

pub(super) fn kiro_kernel_body(input: KiroKernelInput<'_>) -> Vec<u8> {
    kiro_kernel(input).unwrap_or_else(|error| panic!("kernel Kiro kernel failed: {error:?}"))
}

pub fn kiro_provider_core_strip_external_tool_controls(
    body: &str,
    sub_agent: bool,
) -> Result<Vec<u8>, prodex_kernel::KernelError> {
    prodex_kernel::rich::kiro_strip_external_tool_controls_json(body, sub_agent)
}

fn kiro_validation_error(
    plan: KiroRequestValidationPlan,
    object: &serde_json::Map<String, Value>,
) -> Result<(), KiroProviderCoreRequestError> {
    use KiroRequestValidationPlan as Plan;

    let (code, message): (&str, std::borrow::Cow<'_, str>) = match plan.reason {
        Plan::REASON_NONE => return Ok(()),
        Plan::REASON_CHAT_RESPONSE_FORMAT => (
            "unsupported_response_format",
            "Kiro provider only supports chat response_format type 'text' right now".into(),
        ),
        Plan::REASON_CHAT_CHOICE_COUNT => (
            "unsupported_choice_count",
            "Kiro provider only supports chat completion parameter n=1 right now".into(),
        ),
        Plan::REASON_CHAT_STOP => (
            "unsupported_stop",
            "Kiro provider does not support chat stop sequences right now".into(),
        ),
        Plan::REASON_CHAT_TEMPERATURE => (
            "unsupported_temperature",
            "Kiro provider does not support non-default chat temperature right now".into(),
        ),
        Plan::REASON_CHAT_TOP_P => (
            "unsupported_top_p",
            "Kiro provider does not support non-default chat top_p right now".into(),
        ),
        Plan::REASON_CHAT_PRESENCE_PENALTY => (
            "unsupported_presence_penalty",
            "Kiro provider does not support non-default chat presence_penalty right now".into(),
        ),
        Plan::REASON_CHAT_FREQUENCY_PENALTY => (
            "unsupported_frequency_penalty",
            "Kiro provider does not support non-default chat frequency_penalty right now".into(),
        ),
        Plan::REASON_CHAT_SEED => (
            "unsupported_seed",
            "Kiro provider does not support chat seed right now".into(),
        ),
        Plan::REASON_CHAT_PARALLEL_TOOL_CALLS => (
            "unsupported_parallel_tool_calls",
            "Kiro provider does not support chat parallel_tool_calls right now".into(),
        ),
        Plan::REASON_RESPONSE_STOP => (
            "unsupported_stop",
            "Kiro ACP does not expose stop-sequence controls".into(),
        ),
        Plan::REASON_TOP_LOGPROBS => (
            "unsupported_logprobs",
            "Kiro ACP does not expose top_logprobs".into(),
        ),
        Plan::REASON_RESPONSE_FORMAT => (
            "unsupported_response_format",
            "Kiro ACP supports only text response format".into(),
        ),
        Plan::REASON_TOOL_CHOICE => (
            "unsupported_tool_choice",
            "Kiro ACP owns tool selection and cannot honor tool_choice".into(),
        ),
        Plan::REASON_TOOLS => (
            "unsupported_tools",
            "Kiro ACP owns its tool inventory and cannot execute external tools".into(),
        ),
        Plan::REASON_WEB_SEARCH => (
            "unsupported_web_search_options",
            "Kiro ACP owns web search and cannot honor web_search_options".into(),
        ),
        Plan::REASON_TOKEN_LIMIT => {
            let field = match plan.detail {
                0 => "max_output_tokens",
                1 => "max_tokens",
                2 => "max_completion_tokens",
                _ => {
                    return Err(KiroProviderCoreRequestError::new(
                        "Kiro request capability validation returned an invalid token limit field",
                        "invalid_request",
                    ));
                }
            };
            let message = if plan.detail_is_invalid {
                format!("Kiro {field} must be a positive integer")
            } else {
                format!("Kiro {field} ACP does not expose the {field} control")
            };
            ("unsupported_token_limit", message.into())
        }
        Plan::REASON_GENERATION_CONTROL => {
            let field = match plan.detail {
                1 => "top_p",
                2 => "seed",
                _ => "temperature",
            };
            (
                "unsupported_generation_control",
                format!("Kiro ACP does not expose the {field} control").into(),
            )
        }
        Plan::REASON_LOGPROBS if plan.detail_is_invalid => {
            ("invalid_logprobs", "Kiro logprobs must be a boolean".into())
        }
        Plan::REASON_LOGPROBS => (
            "unsupported_logprobs",
            "Kiro ACP does not expose log probabilities".into(),
        ),
        Plan::REASON_REASONING_EFFORT => {
            let effort = object
                .get("reasoning")
                .and_then(|reasoning| reasoning.get("effort"))
                .or_else(|| object.get("reasoning_effort"))
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            (
                "unsupported_reasoning_effort",
                format!("Kiro ACP does not support reasoning effort `{effort}`").into(),
            )
        }
        _ => (
            "invalid_request",
            "Kiro request capability validation returned an unknown reason".into(),
        ),
    };
    Err(KiroProviderCoreRequestError::new(message, code))
}

pub fn kiro_provider_core_chat_completions_request_body(
    body: &[u8],
) -> Result<Vec<u8>, KiroProviderCoreRequestError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| {
        KiroProviderCoreRequestError::new(
            "Kiro chat completions request body must be valid JSON",
            "invalid_json",
        )
    })?;
    let Some(object) = value.as_object() else {
        return Err(KiroProviderCoreRequestError::new(
            "Kiro chat completions request body must be a JSON object",
            "invalid_request_body",
        ));
    };

    let canonical = serde_json::to_string(&value).map_err(|_| {
        KiroProviderCoreRequestError::new(
            "failed to serialize Kiro chat completions request",
            "invalid_request_body",
        )
    })?;
    let plan = kiro_validate_request_json(
        KiroRequestValidationMode::ChatCompletions,
        &canonical,
        false,
    )
    .unwrap_or_else(|error| panic!("kernel Kiro raw request validation failed: {error:?}"));
    kiro_validation_error(plan, object)?;

    let rewritten = kiro_rewrite_chat_request_json(&canonical)
        .unwrap_or_else(|error| panic!("kernel Kiro raw chat rewrite failed: {error:?}"));
    match rewritten.issue {
        KiroChatRewriteIssue::None => {}
        KiroChatRewriteIssue::MissingMessages => {
            return Err(KiroProviderCoreRequestError::new(
                "Kiro chat completions request is missing messages",
                "missing_messages",
            ));
        }
        KiroChatRewriteIssue::InvalidMessages => {
            return Err(KiroProviderCoreRequestError::new(
                "Kiro chat completions messages must be an array",
                "invalid_messages",
            ));
        }
    }
    kiro_provider_core_responses_request_body(&rewritten.body, false)
}
pub(super) fn kiro_provider_core_responses_request_body(
    body: &[u8],
    allow_token_limit: bool,
) -> Result<Vec<u8>, KiroProviderCoreRequestError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| {
        KiroProviderCoreRequestError::new(
            "Kiro Responses request body must be valid JSON",
            "invalid_json",
        )
    })?;
    provider_core_chat_compatible_validate_top_level_request_shape(&value, "Kiro")
        .map_err(kiro_invalid_request)?;
    let object = value.as_object().expect("validated request object");

    kiro_validate_response_input(object)?;
    let raw = std::str::from_utf8(body).expect("valid JSON is valid UTF-8");
    let plan =
        kiro_validate_request_json(KiroRequestValidationMode::Responses, raw, allow_token_limit)
            .unwrap_or_else(|error| panic!("kernel Kiro raw request validation failed: {error:?}"));
    if matches!(
        plan.reason,
        KiroRequestValidationPlan::REASON_NONE | KiroRequestValidationPlan::REASON_REASONING_EFFORT
    ) {
        deepseek_provider_core_validate_reasoning_shape(&value, "Kiro")
            .map_err(kiro_invalid_request)?;
    }
    kiro_validation_error(plan, object)?;
    deepseek_provider_core_reject_beta_completion_fields(&value, "Kiro")
        .map_err(kiro_invalid_request)?;
    deepseek_provider_core_reject_unsupported_request_fields(&value, "Kiro")
        .map_err(kiro_invalid_request)?;
    if allow_token_limit && object.contains_key("messages") && !object.contains_key("input") {
        let canonical =
            serde_json::to_string(&value).expect("Kiro Anthropic Messages request serializes");
        let mut input_value = KiroKernelInput::new(KiroKernelOperation::AnthropicRequestRewrite);
        input_value.input = Some(&canonical);
        return Ok(kiro_kernel_body(input_value));
    }
    let model = object.get("model").and_then(Value::as_str);
    let input = object
        .get("input")
        .map(|value| serde_json::to_string(value).expect("Kiro request input serializes"));
    let extra = object
        .iter()
        .filter(|(key, _)| !matches!(key.as_str(), "model" | "input"))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<serde_json::Map<_, _>>();
    let extra =
        serde_json::to_string(&Value::Object(extra)).expect("Kiro request extra fields serialize");
    let mut input_value = KiroKernelInput::new(KiroKernelOperation::RequestBody);
    input_value.model = model;
    input_value.input = input.as_deref();
    input_value.extra = Some(&extra);
    Ok(kiro_kernel_body(input_value))
}

fn kiro_validate_response_input(
    object: &serde_json::Map<String, Value>,
) -> Result<(), KiroProviderCoreRequestError> {
    if let Some(input) = object.get("input").and_then(Value::as_array) {
        for item in input {
            deepseek_provider_core_validate_supported_input_item(item, false, "Kiro")
                .map_err(kiro_invalid_request)?;
        }
    }
    Ok(())
}

fn kiro_invalid_request(message: String) -> KiroProviderCoreRequestError {
    KiroProviderCoreRequestError::new(message, "invalid_request")
}
