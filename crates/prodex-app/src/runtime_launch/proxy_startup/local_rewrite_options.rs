use super::anthropic_rewrite::RuntimeAnthropicProviderAuth;
use super::deepseek_rewrite::RuntimeDeepSeekWebSearchMode;
use super::gemini_rewrite::RuntimeGeminiProviderAuth;
use super::local_rewrite_copilot::RuntimeCopilotProviderAuth;
use super::local_rewrite_kiro::RuntimeKiroProfileAuth;
use super::provider_bridge::RuntimeProviderBridgeKind;
use prodex_core::AppPaths;
use prodex_state::AppState;

#[derive(Clone)]
pub(crate) enum RuntimeLocalRewriteProviderOptions {
    Anthropic {
        auth: RuntimeAnthropicProviderAuth,
    },
    Copilot {
        auth: RuntimeCopilotProviderAuth,
    },
    OpenAiResponses {
        api_keys: Vec<String>,
        local: bool,
    },
    DeepSeek {
        api_keys: Vec<String>,
        strict_tools: bool,
        beta_base_url: String,
        web_search_mode: RuntimeDeepSeekWebSearchMode,
    },
    Gemini {
        auth: RuntimeGeminiProviderAuth,
        thinking_budget_tokens: Option<u64>,
        model_resolution: crate::RuntimeGeminiModelResolution,
    },
    Kiro {
        auth: RuntimeKiroProfileAuth,
    },
}

impl RuntimeLocalRewriteProviderOptions {
    pub(super) fn follows_upstream_redirects(&self) -> bool {
        match self {
            Self::OpenAiResponses { local, .. } => !local,
            Self::Anthropic { .. }
            | Self::Copilot { .. }
            | Self::DeepSeek { .. }
            | Self::Gemini { .. }
            | Self::Kiro { .. } => false,
        }
    }

    pub(super) fn bridge_kind(&self) -> RuntimeProviderBridgeKind {
        match self {
            Self::Anthropic { .. } => RuntimeProviderBridgeKind::Anthropic,
            Self::Copilot { .. } => RuntimeProviderBridgeKind::Copilot,
            Self::OpenAiResponses { .. } => RuntimeProviderBridgeKind::OpenAiResponses,
            Self::DeepSeek { .. } => RuntimeProviderBridgeKind::DeepSeek,
            Self::Gemini { .. } => RuntimeProviderBridgeKind::Gemini,
            Self::Kiro { .. } => RuntimeProviderBridgeKind::Kiro,
        }
    }
}

pub(crate) struct RuntimeLocalRewriteProxyStartOptions<'a> {
    pub(crate) paths: &'a AppPaths,
    pub(crate) state: &'a AppState,
    pub(crate) upstream_base_url: String,
    pub(crate) provider: RuntimeLocalRewriteProviderOptions,
    pub(crate) upstream_no_proxy: bool,
    pub(crate) smart_context_enabled: bool,
    pub(crate) presidio_redaction_enabled: bool,
    pub(crate) model_context_window_tokens: Option<u64>,
    pub(crate) preferred_listen_addr: Option<&'a str>,
}

#[cfg(test)]
mod tests {
    use super::{RuntimeAnthropicProviderAuth, RuntimeLocalRewriteProviderOptions};

    #[test]
    fn external_provider_http_redirect_policy() {
        let anthropic = RuntimeLocalRewriteProviderOptions::Anthropic {
            auth: RuntimeAnthropicProviderAuth::ApiKeys {
                api_keys: Vec::new(),
            },
        };
        let local = RuntimeLocalRewriteProviderOptions::OpenAiResponses {
            api_keys: Vec::new(),
            local: true,
        };
        let openai_compatible = RuntimeLocalRewriteProviderOptions::OpenAiResponses {
            api_keys: Vec::new(),
            local: false,
        };

        assert!(!anthropic.follows_upstream_redirects());
        assert!(!local.follows_upstream_redirects());
        assert!(openai_compatible.follows_upstream_redirects());
    }
}
