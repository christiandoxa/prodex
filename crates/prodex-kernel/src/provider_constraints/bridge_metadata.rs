use crate::{KernelError, provider_registry::ALIASES};

fn value_at<T: Copy>(values: &[T], index: i64) -> Result<T, KernelError> {
    usize::try_from(index)
        .ok()
        .and_then(|index| values.get(index).copied())
        .ok_or(KernelError::InvalidInput)
}

pub fn provider_id_label(value: i64) -> Result<&'static str, KernelError> {
    value_at(&ALIASES, value)?
        .first()
        .copied()
        .ok_or(KernelError::InvalidInput)
}

pub fn provider_wire_format_label(value: i64) -> Result<&'static str, KernelError> {
    value_at(
        &[
            "openai-responses",
            "openai-chat-completions",
            "anthropic-messages",
            "gemini-generate-content",
            "passthrough",
        ],
        value,
    )
}

pub fn provider_endpoint_label(value: i64) -> Result<&'static str, KernelError> {
    value_at(
        &[
            "responses",
            "responses/compact",
            "chat-completions",
            "messages",
            "models",
            "embeddings",
            "images",
            "audio",
            "batches",
            "rerank",
            "a2a",
        ],
        value,
    )
}

const CAPABILITY_LABELS: [&str; 7] = [
    "native",
    "translated",
    "passthrough",
    "emulated",
    "partial",
    "unsupported",
    "untested",
];

pub fn provider_capability_status_label(value: i64) -> Result<&'static str, KernelError> {
    value_at(&CAPABILITY_LABELS, value)
}

#[derive(Clone, Copy)]
struct BridgeProvider {
    registry_id: i64,
    header_label: &'static str,
    adapter_label: Option<&'static str>,
    tool_name_max_bytes: usize,
}

const BRIDGE_PROVIDERS: [BridgeProvider; 6] = [
    BridgeProvider {
        registry_id: 1,
        header_label: "Anthropic",
        adapter_label: None,
        tool_name_max_bytes: 64,
    },
    BridgeProvider {
        registry_id: 2,
        header_label: "Copilot",
        adapter_label: None,
        tool_name_max_bytes: 64,
    },
    BridgeProvider {
        registry_id: 0,
        header_label: "OpenAI",
        adapter_label: Some("OpenAI-compatible"),
        tool_name_max_bytes: 128,
    },
    BridgeProvider {
        registry_id: 3,
        header_label: "DeepSeek",
        adapter_label: None,
        tool_name_max_bytes: 64,
    },
    BridgeProvider {
        registry_id: 4,
        header_label: "Google Gemini",
        adapter_label: Some("Gemini OpenAI-compatible"),
        tool_name_max_bytes: 128,
    },
    BridgeProvider {
        registry_id: 5,
        header_label: "Kiro",
        adapter_label: None,
        tool_name_max_bytes: 64,
    },
];

pub fn provider_bridge_rate_limit_header_prefix(
    provider: i64,
) -> Result<&'static str, KernelError> {
    provider_id_label(value_at(&BRIDGE_PROVIDERS, provider)?.registry_id)
}

pub fn provider_bridge_rate_limit_header_label(provider: i64) -> Result<&'static str, KernelError> {
    Ok(value_at(&BRIDGE_PROVIDERS, provider)?.header_label)
}

pub fn provider_bridge_chat_compatible_adapter_label(
    provider: i64,
) -> Result<&'static str, KernelError> {
    let metadata = value_at(&BRIDGE_PROVIDERS, provider)?;
    Ok(metadata.adapter_label.unwrap_or(metadata.header_label))
}

pub fn provider_bridge_function_tool_name_max_bytes(provider: i64) -> Result<usize, KernelError> {
    Ok(value_at(&BRIDGE_PROVIDERS, provider)?.tool_name_max_bytes)
}

pub fn provider_bridge_native_passthrough(
    provider: i64,
    route_kind: i64,
    capability_status: i64,
) -> Result<bool, KernelError> {
    let provider = value_at(&BRIDGE_PROVIDERS, provider)?;
    if !(-1..=6).contains(&route_kind) {
        return Err(KernelError::InvalidInput);
    }
    // An unrecognized route remains an upstream passthrough.
    if route_kind == -1 {
        return Ok(true);
    }
    let _ = value_at(&CAPABILITY_LABELS, capability_status)?;
    if provider.registry_id == 0 {
        // OpenAI's native exception also covers the model catalog routes.
        return Ok(route_kind != 1);
    }
    // Compact and model catalog routes are handled by the bridge.
    Ok(!matches!(route_kind, 1 | 5 | 6) && matches!(capability_status, 0 | 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passthrough_preserves_unknown_route_and_openai_route_precedence() {
        assert_eq!(provider_bridge_native_passthrough(4, -1, -1), Ok(true));
        assert_eq!(
            provider_bridge_native_passthrough(-1, -1, -1),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            provider_bridge_native_passthrough(2, 5, -1),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(provider_bridge_native_passthrough(2, 5, 3), Ok(true));
        assert_eq!(provider_bridge_native_passthrough(2, 1, 0), Ok(false));
        assert_eq!(provider_bridge_native_passthrough(0, 5, 0), Ok(false));
        assert_eq!(provider_bridge_native_passthrough(4, 0, 2), Ok(true));
    }
}
