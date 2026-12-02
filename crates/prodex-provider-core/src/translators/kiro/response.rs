//! Kiro provider response compatibility helpers.

use prodex_kernel::KernelError;
use prodex_kernel::rich::{CatalogModel, KIRO_RESPONSE_MAX_BYTES, resolve_catalog_model_exact};
use serde_json::{Value, json};

/// Legacy value-returning adapter. Use the fallible variant for untrusted responses.
///
/// # Panics
///
/// Panics if the bounded kernel rewrite fails.
pub fn kiro_provider_core_chat_completion_value_from_response(
    response: &Value,
    request_id: u64,
) -> Value {
    kiro_provider_core_try_chat_completion_value_from_response(response, request_id)
        .unwrap_or_else(|error| panic!("kernel Kiro raw response rewrite failed: {error:?}"))
}

/// Rewrites a Kiro response as Chat Completions or returns a bounded kernel error.
pub fn kiro_provider_core_try_chat_completion_value_from_response(
    response: &Value,
    request_id: u64,
) -> Result<Value, KernelError> {
    let canonical = serde_json::to_string(response).map_err(|_| KernelError::InvalidInput)?;
    if canonical.len() > KIRO_RESPONSE_MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let body = prodex_kernel::rich::kiro_rewrite_chat_response_json(&canonical, request_id)?;
    serde_json::from_slice(&body).map_err(|_| KernelError::InvalidOutput)
}

pub fn kiro_provider_core_apply_response_runtime_metadata(
    response: &mut Value,
    profile_name: &str,
    requested_model: Option<&str>,
    created_at: Option<u64>,
) {
    if let Some(created_at) = created_at {
        response["created_at"] = Value::from(created_at);
    }
    response["metadata"]["kiro"]["profile_name"] = Value::String(profile_name.to_string());
    if let Some(model) = requested_model.filter(|model| !model.is_empty()) {
        response["requested_model"] = Value::String(model.to_string());
    }
}

pub fn kiro_provider_core_response_has_tool_calls(response: &Value) -> bool {
    response
        .get("output")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items
                .iter()
                .any(|item| item.get("type").and_then(Value::as_str) == Some("function_call"))
        })
}

pub fn kiro_provider_core_model_list_value(model_catalog: &[Value]) -> Value {
    json!({"object": "list", "data": model_catalog})
}

pub fn kiro_provider_core_model_value_or_not_found(
    model_catalog: &[Value],
    model_id: &str,
) -> (u16, Value) {
    let indexed = model_catalog
        .iter()
        .enumerate()
        .filter_map(|(index, model)| {
            model
                .get("id")
                .and_then(Value::as_str)
                .map(|id| (index, id))
        })
        .collect::<Vec<_>>();
    let catalog = indexed
        .iter()
        .map(|(_, id)| CatalogModel { id, aliases: &[] })
        .collect::<Vec<_>>();
    if let Some(index) = resolve_catalog_model_exact(&catalog, model_id)
        .expect("kernel exact Kiro model lookup failed")
    {
        return (200, model_catalog[indexed[index].0].clone());
    }
    (
        404,
        kiro_provider_core_invalid_request_error_value(
            &format!("model '{model_id}' is not available for kiro"),
            "model_not_found",
        ),
    )
}

pub fn kiro_provider_core_invalid_request_error_value(message: &str, code: &str) -> Value {
    json!({"error": {"message": message, "type": "invalid_request_error", "code": code}})
}

pub fn kiro_provider_core_unsupported_path_error_value(path: &str) -> Value {
    kiro_provider_core_invalid_request_error_value(
        &format!("Kiro provider does not support {path} yet"),
        "unsupported_path",
    )
}

pub fn kiro_provider_core_chat_completion_finish_reason(
    response: &Value,
    has_tool_calls: bool,
) -> &'static str {
    if has_tool_calls {
        "tool_calls"
    } else if response
        .pointer("/incomplete_details/reason")
        .and_then(Value::as_str)
        == Some("max_output_tokens")
    {
        "length"
    } else {
        "stop"
    }
}

pub fn kiro_provider_core_chat_completion_finish_reason_from_response(
    response: &Value,
) -> &'static str {
    kiro_provider_core_chat_completion_finish_reason(
        response,
        kiro_provider_core_response_has_tool_calls(response),
    )
}

pub fn kiro_provider_core_anthropic_message_value_from_response(
    response: &Value,
    requested_model: &str,
) -> Value {
    let canonical = serde_json::to_string(response).expect("Kiro Anthropic response serializes");
    let body =
        prodex_kernel::rich::kiro_rewrite_anthropic_response_json(&canonical, requested_model)
            .unwrap_or_else(|error| {
                panic!("kernel Kiro Anthropic response rewrite failed: {error:?}")
            });
    serde_json::from_slice(&body).unwrap_or_else(|error| {
        panic!("kernel Kiro Anthropic response rewrite returned invalid JSON: {error}")
    })
}

pub fn kiro_provider_core_anthropic_sse_body(message: &Value) -> Result<Vec<u8>, KernelError> {
    let canonical = serde_json::to_string(message).map_err(|_| KernelError::InvalidInput)?;
    prodex_kernel::rich::kiro_anthropic_sse_body(&canonical)
}
