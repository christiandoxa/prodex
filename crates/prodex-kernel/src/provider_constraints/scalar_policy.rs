//! Provider reasoning, prompt limits, and boolean tokens.

use crate::{KernelError, provider_boolean_token::classify_boolean_token};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderReasoningEffortClass {
    None,
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
    Max,
    Ultra,
    Unknown,
}

const REASONING_EFFORTS: [(ProviderReasoningEffortClass, &str); 8] = [
    (ProviderReasoningEffortClass::None, "none"),
    (ProviderReasoningEffortClass::Minimal, "minimal"),
    (ProviderReasoningEffortClass::Low, "low"),
    (ProviderReasoningEffortClass::Medium, "medium"),
    (ProviderReasoningEffortClass::High, "high"),
    (ProviderReasoningEffortClass::XHigh, "xhigh"),
    (ProviderReasoningEffortClass::Max, "max"),
    (ProviderReasoningEffortClass::Ultra, "ultra"),
];

pub fn provider_reasoning_effort_label(effort: i64) -> Result<Option<&'static str>, KernelError> {
    if effort == REASONING_EFFORTS.len() as i64 {
        return Ok(None);
    }
    usize::try_from(effort)
        .ok()
        .and_then(|index| REASONING_EFFORTS.get(index))
        .map(|&(_, label)| Some(label))
        .ok_or(KernelError::InvalidInput)
}

pub fn provider_reasoning_effort_class(
    value: &str,
) -> Result<ProviderReasoningEffortClass, KernelError> {
    let value = value.trim();
    Ok(REASONING_EFFORTS
        .iter()
        .find(|(_, label)| value.eq_ignore_ascii_case(label))
        .map_or(ProviderReasoningEffortClass::Unknown, |&(class, _)| class))
}

pub fn provider_boolean_token(value: &str) -> Result<Option<bool>, KernelError> {
    Ok(classify_boolean_token(value.trim()))
}

const COPILOT_PROMPT_LIMITS: &[(usize, &[&str])] = &[
    (
        272_000,
        &[
            "auto",
            "codex",
            "gpt-5.6-sol",
            "gpt-5.6-terra",
            "gpt-5.3-codex",
            "gpt-5.1-codex",
            "gpt-5.1-codex-max",
            "gpt-5.1-codex-mini",
        ],
    ),
    (922_000, &["gpt-5.5", "gpt-5.4"]),
    (
        936_000,
        &[
            "claude-sonnet-4.6",
            "claude-opus-4.8",
            "claude-opus-4.7",
            "claude-opus-4.6",
            "gemini-3.1-pro-preview",
            "gemini-3.5-flash",
        ],
    ),
    (
        128_000,
        &["gpt-5-mini", "gpt-5.4-mini", "gpt-5.4-nano", "raptor-mini"],
    ),
];

pub fn provider_copilot_prompt_token_limit(model: &str) -> Result<Option<usize>, KernelError> {
    let model = model.trim();
    Ok(COPILOT_PROMPT_LIMITS.iter().find_map(|&(limit, names)| {
        names
            .iter()
            .any(|name| model.eq_ignore_ascii_case(name))
            .then_some(limit)
    }))
}
