use crate::{ProviderTransformLoss, ProviderTransformResult};

#[path = "bridge/chat_compat.rs"]
mod chat_compat;
#[path = "bridge/chat_compat/local.rs"]
mod local_chat;
pub use self::local_chat::{
    provider_core_local_chat_parallel_control, provider_core_local_chat_system_messages,
};

pub use self::chat_compat::{
    provider_core_chat_compatible_created_at, provider_core_chat_compatible_responses_usage,
    provider_core_chat_compatible_responses_value_from_chat_value,
    provider_core_chat_compatible_responses_value_from_chat_value_with_fallback_ids,
    provider_core_chat_compatible_rtk_wrapped_tool_arguments,
    provider_core_chat_compatible_tool_call_thought_signature,
    provider_core_chat_compatible_validate_top_level_request_shape,
    provider_core_split_flat_namespace_tool_name,
};

pub fn provider_core_lossless_body(result: Option<&ProviderTransformResult>) -> Option<Vec<u8>> {
    let result = result?;
    match result.loss {
        ProviderTransformLoss::Lossless => result.body.clone(),
        ProviderTransformLoss::DegradedButSafe { .. }
        | ProviderTransformLoss::Rejected { .. }
        | ProviderTransformLoss::UnsupportedUpstream { .. } => None,
    }
}

pub fn provider_core_rewritten_body(result: Option<&ProviderTransformResult>) -> Option<Vec<u8>> {
    provider_core_rewritten_body_ref(result).map(<[u8]>::to_vec)
}

fn provider_core_rewritten_body_ref(result: Option<&ProviderTransformResult>) -> Option<&[u8]> {
    let result = result?;
    match result.loss {
        ProviderTransformLoss::Lossless | ProviderTransformLoss::DegradedButSafe { .. } => {
            result.body.as_deref()
        }
        ProviderTransformLoss::Rejected { .. }
        | ProviderTransformLoss::UnsupportedUpstream { .. } => None,
    }
}

pub fn provider_core_rewritten_json_value(
    result: Option<&ProviderTransformResult>,
) -> Option<serde_json::Value> {
    serde_json::from_slice(provider_core_rewritten_body_ref(result)?).ok()
}

#[cfg(test)]
#[path = "bridge/tests.rs"]
mod tests;
