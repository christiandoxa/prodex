#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextModelContextWindow {
    pub tokens: u64,
    pub source: &'static str,
    pub registry_version: &'static str,
}

pub const SMART_CONTEXT_MODEL_REGISTRY_VERSION: &str = "smart-context-model-registry-v3";

pub fn smart_context_model_context_window(
    model_name: Option<&str>,
) -> Option<SmartContextModelContextWindow> {
    let key = super::core::normalized_model_name(model_name?)?.to_ascii_lowercase();
    // These fallback values reflect the native context defaults.
    let tokens = match key.as_str() {
        "gpt-6.2-astra" | "gpt-6.3-astra" => 272_000,
        "gpt-6.2-sol" => 500_000,
        "unsloth/qwen3.5-35b-a3b" => 16_384,
        "gpt-5.6-luna" | "gpt-6-astra" | "gpt-6.1-sol" | "gpt-6.1-terra" | "gpt-6-sol"
        | "gpt-6-luna" => 872_000,
        "gpt-5.3-codex" | "gpt-5.4" | "gpt-5.5" | "claude-sonnet-4-6" => 1_000_000,
        "gpt-5.1-codex" => 200_000,
        model if model.starts_with("claude-") => 200_000,
        model if model.starts_with("gemini-") => 1_048_576,
        model if model.starts_with("deepseek-") => 128_000,
        _ => return None,
    };
    Some(SmartContextModelContextWindow {
        tokens,
        source: "model_registry",
        registry_version: SMART_CONTEXT_MODEL_REGISTRY_VERSION,
    })
}
