//! Provider capabilities, runtime defaults, and name resolution.

use crate::MojoError;

pub const PROVIDER_REGISTRY_ABI_VERSION: i64 = 1;
pub const PROVIDER_REGISTRY_PROVIDER_COUNT: usize = 8;
pub const PROVIDER_REGISTRY_ENDPOINT_COUNT: usize = 11;
pub const PROVIDER_RUNTIME_METADATA_ABI_VERSION: i64 = 1;

const RESPONSES_WIRE: i64 = 0;
const CHAT_WIRE: i64 = 1;
const GEMINI_WIRE: i64 = 3;
const PASSTHROUGH_WIRE: i64 = 4;

const NATIVE: i64 = 0;
const TRANSLATED: i64 = 1;
const PASSTHROUGH: i64 = 2;
const EMULATED: i64 = 3;
const UNSUPPORTED: i64 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderRegistryPlan {
    pub provider: i64,
    pub client_wire: i64,
    pub upstream_wire: i64,
    pub response_wire: i64,
    pub supports_streaming: bool,
    pub supports_model_fallback: bool,
    pub endpoint_mask: u64,
    pub passthrough_mask: u64,
    pub capability_statuses: [i64; PROVIDER_REGISTRY_ENDPOINT_COUNT],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRuntimeMetadataPlan {
    pub provider: i64,
    pub model_provider_id: String,
    pub display_name: String,
    pub codex_provider_name: String,
    pub default_model: String,
    pub default_base_url: Option<String>,
    pub default_context_window: usize,
    pub default_auto_compact_token_limit: usize,
    pub web_search_mode: String,
    pub image_generation_enabled: bool,
}

pub fn provider_plan(provider: i64) -> Result<ProviderRegistryPlan, MojoError> {
    // Entries follow ProviderEndpoint order. Trailing endpoints default to unsupported.
    let (upstream_wire, capabilities): (i64, &[i64]) = match provider {
        0 => (
            RESPONSES_WIRE,
            &[
                NATIVE,
                EMULATED,
                NATIVE,
                UNSUPPORTED,
                NATIVE,
                NATIVE,
                NATIVE,
                NATIVE,
                NATIVE,
            ],
        ),
        1 | 3 => (
            CHAT_WIRE,
            &[TRANSLATED, EMULATED, PASSTHROUGH, PASSTHROUGH, EMULATED],
        ),
        2 => (
            RESPONSES_WIRE,
            &[NATIVE, PASSTHROUGH, PASSTHROUGH, PASSTHROUGH, EMULATED],
        ),
        4 => (
            GEMINI_WIRE,
            &[
                TRANSLATED,
                EMULATED,
                PASSTHROUGH,
                PASSTHROUGH,
                EMULATED,
                PASSTHROUGH,
            ],
        ),
        5 => (
            PASSTHROUGH_WIRE,
            &[TRANSLATED, EMULATED, TRANSLATED, TRANSLATED, EMULATED],
        ),
        6 => (
            RESPONSES_WIRE,
            &[
                PASSTHROUGH,
                EMULATED,
                PASSTHROUGH,
                PASSTHROUGH,
                PASSTHROUGH,
                PASSTHROUGH,
                PASSTHROUGH,
                PASSTHROUGH,
                PASSTHROUGH,
                PASSTHROUGH,
                PASSTHROUGH,
            ],
        ),
        7 => (RESPONSES_WIRE, &[PASSTHROUGH]),
        _ => return Err(MojoError::InvalidInput),
    };
    let mut capability_statuses = [UNSUPPORTED; PROVIDER_REGISTRY_ENDPOINT_COUNT];
    capability_statuses[..capabilities.len()].copy_from_slice(capabilities);
    let mut endpoint_mask = 0;
    let mut passthrough_mask = 0;
    for (endpoint, status) in capability_statuses.iter().copied().enumerate() {
        if status != UNSUPPORTED {
            endpoint_mask |= 1 << endpoint;
        }
        if status == PASSTHROUGH || (status == NATIVE && matches!(provider, 0 | 2)) {
            passthrough_mask |= 1 << endpoint;
        }
    }
    Ok(ProviderRegistryPlan {
        provider,
        client_wire: RESPONSES_WIRE,
        upstream_wire,
        response_wire: RESPONSES_WIRE,
        supports_streaming: true,
        supports_model_fallback: matches!(provider, 1..=4),
        endpoint_mask,
        passthrough_mask,
        capability_statuses,
    })
}

// The first alias is the canonical provider ID used at the wire boundary.
pub(crate) const ALIASES: [&[&str]; PROVIDER_REGISTRY_PROVIDER_COUNT] = [
    &[
        "openai",
        "openai-responses",
        "openai_compatible",
        "openai-compatible",
    ],
    &["anthropic", "claude"],
    &["copilot", "github-copilot", "github_copilot"],
    &["deepseek"],
    &["gemini", "google"],
    &["kiro"],
    &["local", "local-openai", "local_openai"],
    &["opencode", "opencode-go"],
];

fn registry_name(value: &str) -> Result<&str, MojoError> {
    if value.len() > 65_536 {
        return Err(MojoError::InvalidInput);
    }
    Ok(value.trim())
}

fn alias_provider(value: &str) -> Option<i64> {
    ALIASES
        .iter()
        .position(|aliases| {
            aliases
                .iter()
                .any(|alias| value.eq_ignore_ascii_case(alias))
        })
        .map(|index| index as i64)
}

pub fn resolve_alias(value: &str) -> Result<Option<i64>, MojoError> {
    Ok(alias_provider(registry_name(value)?))
}

pub fn resolve_model_provider_id(value: &str) -> Result<Option<i64>, MojoError> {
    let value = registry_name(value)?;
    // Codex uses this plain ID for OpenCode's pay-as-you-go endpoint.
    if value.eq_ignore_ascii_case("opencode") {
        return Ok(None);
    }
    if let Some(provider) = alias_provider(value) {
        return Ok(Some(provider));
    }
    if value.eq_ignore_ascii_case("prodex-openai-governed-http") {
        return Ok(Some(0));
    }
    Ok(RUNTIME_METADATA
        .iter()
        .position(|entry| value.eq_ignore_ascii_case(entry.model_provider_id))
        .map(|index| index as i64 + 1))
}

struct RuntimeMetadata {
    model_provider_id: &'static str,
    display_name: &'static str,
    codex_provider_name: &'static str,
    default_model: &'static str,
    default_base_url: Option<&'static str>,
    default_context_window: usize,
    default_auto_compact_token_limit: usize,
    web_search_mode: &'static str,
    image_generation_enabled: bool,
}

// Provider IDs start at one here because OpenAI has no runtime override.
const RUNTIME_METADATA: [RuntimeMetadata; PROVIDER_REGISTRY_PROVIDER_COUNT - 1] = [
    RuntimeMetadata {
        model_provider_id: "prodex-anthropic",
        display_name: "Anthropic Claude",
        codex_provider_name: "Anthropic Claude",
        default_model: "claude-sonnet-5-5",
        default_base_url: Some("https://api.anthropic.com/v1"),
        default_context_window: 1_000_000,
        default_auto_compact_token_limit: 950_000,
        web_search_mode: "live",
        image_generation_enabled: false,
    },
    RuntimeMetadata {
        model_provider_id: "prodex-copilot",
        display_name: "GitHub Copilot",
        codex_provider_name: "OpenAI",
        default_model: "gpt-6-astra",
        default_base_url: Some("https://api.githubcopilot.com"),
        default_context_window: 1_050_000,
        default_auto_compact_token_limit: 997_500,
        web_search_mode: "live",
        image_generation_enabled: false,
    },
    RuntimeMetadata {
        model_provider_id: "prodex-deepseek",
        display_name: "DeepSeek",
        codex_provider_name: "DeepSeek",
        default_model: "deepseek-v4-pro",
        default_base_url: Some("https://api.deepseek.com"),
        default_context_window: 1_048_576,
        default_auto_compact_token_limit: 900_000,
        web_search_mode: "live",
        image_generation_enabled: false,
    },
    RuntimeMetadata {
        model_provider_id: "prodex-gemini",
        display_name: "Google Gemini",
        codex_provider_name: "Azure",
        default_model: "auto",
        default_base_url: Some("https://generativelanguage.googleapis.com/v1beta"),
        default_context_window: 1_048_576,
        default_auto_compact_token_limit: 900_000,
        web_search_mode: "live",
        image_generation_enabled: true,
    },
    RuntimeMetadata {
        model_provider_id: "prodex-kiro",
        display_name: "Kiro",
        codex_provider_name: "Azure",
        default_model: "auto",
        default_base_url: Some("https://kiro.dev"),
        default_context_window: 1_000_000,
        default_auto_compact_token_limit: 950_000,
        web_search_mode: "live",
        image_generation_enabled: false,
    },
    RuntimeMetadata {
        model_provider_id: "prodex-local",
        display_name: "Prodex Local",
        codex_provider_name: "Prodex Local",
        default_model: "unsloth/qwen3.5-35b-a3b",
        default_base_url: None,
        default_context_window: 16_384,
        default_auto_compact_token_limit: 14_000,
        web_search_mode: "disabled",
        image_generation_enabled: false,
    },
    RuntimeMetadata {
        model_provider_id: "prodex-opencode",
        display_name: "OpenCode Go",
        codex_provider_name: "OpenCode Go",
        default_model: "kimi-k3",
        default_base_url: Some("https://opencode.ai/inference/go/openai/v1"),
        default_context_window: 262_144,
        default_auto_compact_token_limit: 230_000,
        web_search_mode: "disabled",
        image_generation_enabled: false,
    },
];

pub fn runtime_metadata(provider: i64) -> Result<ProviderRuntimeMetadataPlan, MojoError> {
    if !(1..PROVIDER_REGISTRY_PROVIDER_COUNT as i64).contains(&provider) {
        return Err(MojoError::InvalidInput);
    }
    let metadata = &RUNTIME_METADATA[provider as usize - 1];
    Ok(ProviderRuntimeMetadataPlan {
        provider,
        model_provider_id: metadata.model_provider_id.to_owned(),
        display_name: metadata.display_name.to_owned(),
        codex_provider_name: metadata.codex_provider_name.to_owned(),
        default_model: metadata.default_model.to_owned(),
        default_base_url: metadata.default_base_url.map(str::to_owned),
        default_context_window: metadata.default_context_window,
        default_auto_compact_token_limit: metadata.default_auto_compact_token_limit,
        web_search_mode: metadata.web_search_mode.to_owned(),
        image_generation_enabled: metadata.image_generation_enabled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_cover_every_provider_and_alias_resolution_is_stable() {
        for provider in 0..PROVIDER_REGISTRY_PROVIDER_COUNT as i64 {
            let plan = provider_plan(provider).unwrap();
            assert_eq!(plan.provider, provider);
            assert!(plan.endpoint_mask != 0);
            assert!(plan.supports_streaming);
        }
        assert_eq!(resolve_alias("  OPENAI-compatible ").unwrap(), Some(0));
        assert_eq!(resolve_alias("claude").unwrap(), Some(1));
        assert_eq!(resolve_alias("google").unwrap(), Some(4));
        assert_eq!(resolve_alias("unknown").unwrap(), None);
        assert_eq!(resolve_model_provider_id("prodex-gemini").unwrap(), Some(4));
        assert_eq!(resolve_alias("prodex-gemini").unwrap(), None);
        assert_eq!(resolve_alias("\u{2003}OpenCode "), Ok(Some(7)));
        assert_eq!(resolve_model_provider_id("\u{2003}OpenCode "), Ok(None));
        assert_eq!(resolve_model_provider_id("prodex-opencode"), Ok(Some(7)));
        assert_eq!(resolve_alias(&" ".repeat(65_536)), Ok(None));
        assert_eq!(
            resolve_model_provider_id(&" ".repeat(65_537)),
            Err(MojoError::InvalidInput)
        );
    }

    #[test]
    fn runtime_metadata_preserves_every_provider_record() {
        let expected = [
            (
                1,
                "prodex-anthropic",
                "Anthropic Claude",
                "Anthropic Claude",
                "claude-sonnet-5-5",
                Some("https://api.anthropic.com/v1"),
                1_000_000,
                950_000,
                "live",
                false,
            ),
            (
                2,
                "prodex-copilot",
                "GitHub Copilot",
                "OpenAI",
                "gpt-6-astra",
                Some("https://api.githubcopilot.com"),
                1_050_000,
                997_500,
                "live",
                false,
            ),
            (
                3,
                "prodex-deepseek",
                "DeepSeek",
                "DeepSeek",
                "deepseek-v4-pro",
                Some("https://api.deepseek.com"),
                1_048_576,
                900_000,
                "live",
                false,
            ),
            (
                4,
                "prodex-gemini",
                "Google Gemini",
                "Azure",
                "auto",
                Some("https://generativelanguage.googleapis.com/v1beta"),
                1_048_576,
                900_000,
                "live",
                true,
            ),
            (
                5,
                "prodex-kiro",
                "Kiro",
                "Azure",
                "auto",
                Some("https://kiro.dev"),
                1_000_000,
                950_000,
                "live",
                false,
            ),
            (
                6,
                "prodex-local",
                "Prodex Local",
                "Prodex Local",
                "unsloth/qwen3.5-35b-a3b",
                None,
                16_384,
                14_000,
                "disabled",
                false,
            ),
            (
                7,
                "prodex-opencode",
                "OpenCode Go",
                "OpenCode Go",
                "kimi-k3",
                Some("https://opencode.ai/inference/go/openai/v1"),
                262_144,
                230_000,
                "disabled",
                false,
            ),
        ];
        for (
            provider,
            model_provider_id,
            display_name,
            codex_provider_name,
            default_model,
            default_base_url,
            default_context_window,
            default_auto_compact_token_limit,
            web_search_mode,
            image_generation_enabled,
        ) in expected
        {
            assert_eq!(
                runtime_metadata(provider).unwrap(),
                ProviderRuntimeMetadataPlan {
                    provider,
                    model_provider_id: model_provider_id.to_owned(),
                    display_name: display_name.to_owned(),
                    codex_provider_name: codex_provider_name.to_owned(),
                    default_model: default_model.to_owned(),
                    default_base_url: default_base_url.map(str::to_owned),
                    default_context_window,
                    default_auto_compact_token_limit,
                    web_search_mode: web_search_mode.to_owned(),
                    image_generation_enabled,
                }
            );
        }
        assert_eq!(runtime_metadata(0), Err(MojoError::InvalidInput));
        assert_eq!(
            runtime_metadata(PROVIDER_REGISTRY_PROVIDER_COUNT as i64),
            Err(MojoError::InvalidInput)
        );
    }
}
