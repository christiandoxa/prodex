//! Immutable built-in provider implementation registry.

use crate::models::builtin_model_catalog;
use crate::translators::{
    AnthropicTranslator, DeepSeekTranslator, GeminiTranslator, KiroTranslator,
    PassthroughTranslator,
};
use crate::{
    ALL_PROVIDER_ENDPOINTS, ProviderCapabilityStatus, ProviderEndpoint, ProviderId,
    ProviderModelSpec, ProviderRuntimeMetadata, ProviderTranslator, ProviderWireFormat,
    StaticProviderAdapter,
};
use std::sync::LazyLock;

#[path = "implementation_registry/kernel.rs"]
mod kernel;

pub const PROVIDER_IMPLEMENTATION_ORDER: &[ProviderId] = &[
    ProviderId::OpenAi,
    ProviderId::Anthropic,
    ProviderId::Copilot,
    ProviderId::DeepSeek,
    ProviderId::Gemini,
    ProviderId::Kiro,
    ProviderId::Local,
    ProviderId::OpenCode,
];

static OPENAI_TRANSLATOR: PassthroughTranslator = PassthroughTranslator::new(ProviderId::OpenAi);
static ANTHROPIC_TRANSLATOR: AnthropicTranslator = AnthropicTranslator;
static COPILOT_TRANSLATOR: PassthroughTranslator = PassthroughTranslator::new(ProviderId::Copilot);
static DEEPSEEK_TRANSLATOR: DeepSeekTranslator = DeepSeekTranslator;
static GEMINI_TRANSLATOR: GeminiTranslator = GeminiTranslator;
static KIRO_TRANSLATOR: KiroTranslator = KiroTranslator;
static OPENCODE_TRANSLATOR: PassthroughTranslator =
    PassthroughTranslator::new(ProviderId::OpenCode);
static LOCAL_TRANSLATOR: PassthroughTranslator = PassthroughTranslator::new(ProviderId::Local);

#[derive(Clone, Copy)]
struct ProviderImplementationRegistration {
    provider: ProviderId,
    aliases: &'static [&'static str],
    adapter: StaticProviderAdapter,
    translator: &'static dyn ProviderTranslator,
    client_request_format: ProviderWireFormat,
    upstream_request_format: ProviderWireFormat,
    response_format: ProviderWireFormat,
    supports_streaming: bool,
    supports_model_fallback: bool,
    supported_endpoints: &'static [ProviderEndpoint],
    capabilities: &'static [(ProviderEndpoint, ProviderCapabilityStatus)],
    passthrough_endpoints: &'static [ProviderEndpoint],
    model_catalog: &'static [ProviderModelSpec],
    runtime_metadata: Option<&'static ProviderRuntimeMetadata>,
}

pub struct ProviderImplementationDescriptor {
    registration: ProviderImplementationRegistration,
    adapter: StaticProviderAdapter,
    translator: &'static dyn ProviderTranslator,
}

impl ProviderImplementationDescriptor {
    pub const fn provider(&self) -> ProviderId {
        self.registration.provider
    }

    pub fn canonical_label(&self) -> &'static str {
        self.registration.provider.label()
    }

    pub fn display_name(&self) -> &'static str {
        match self.registration.runtime_metadata {
            Some(metadata) => metadata.display_name,
            None if matches!(self.registration.provider, ProviderId::OpenAi) => "OpenAI",
            None => self.registration.provider.label(),
        }
    }

    pub const fn accepted_aliases(&self) -> &'static [&'static str] {
        self.registration.aliases
    }

    pub const fn adapter(&self) -> StaticProviderAdapter {
        self.adapter
    }

    pub fn translator(&self) -> &'static dyn ProviderTranslator {
        self.translator
    }

    pub const fn client_request_format(&self) -> ProviderWireFormat {
        self.registration.client_request_format
    }

    pub const fn upstream_request_format(&self) -> ProviderWireFormat {
        self.registration.upstream_request_format
    }

    pub const fn response_format(&self) -> ProviderWireFormat {
        self.registration.response_format
    }

    pub const fn supports_streaming(&self) -> bool {
        self.registration.supports_streaming
    }

    pub const fn supports_model_fallback(&self) -> bool {
        self.registration.supports_model_fallback
    }

    pub const fn supported_endpoints(&self) -> &'static [ProviderEndpoint] {
        self.registration.supported_endpoints
    }

    pub const fn capabilities(&self) -> &'static [(ProviderEndpoint, ProviderCapabilityStatus)] {
        self.registration.capabilities
    }

    pub const fn passthrough_endpoints(&self) -> &'static [ProviderEndpoint] {
        self.registration.passthrough_endpoints
    }

    pub fn capability_status(&self, endpoint: ProviderEndpoint) -> ProviderCapabilityStatus {
        self.capabilities()
            .iter()
            .find_map(|(candidate, status)| (*candidate == endpoint).then_some(*status))
            .unwrap_or(ProviderCapabilityStatus::Unsupported)
    }

    pub const fn model_catalog(&self) -> &'static [ProviderModelSpec] {
        self.registration.model_catalog
    }

    pub const fn runtime_metadata(&self) -> Option<&'static ProviderRuntimeMetadata> {
        self.registration.runtime_metadata
    }

    pub fn declares_passthrough(
        &self,
        endpoint: ProviderEndpoint,
        from: ProviderWireFormat,
        to: ProviderWireFormat,
    ) -> bool {
        if !self.passthrough_endpoints().contains(&endpoint) {
            return false;
        }
        (from == self.client_request_format() && to == self.upstream_request_format())
            || (from == self.upstream_request_format() && to == self.response_format())
    }
}

pub struct ProviderImplementationRegistry {
    descriptors: Box<[ProviderImplementationDescriptor]>,
}

impl ProviderImplementationRegistry {
    pub fn get(&self, provider: ProviderId) -> Option<&ProviderImplementationDescriptor> {
        self.descriptors
            .iter()
            .find(|descriptor| descriptor.provider() == provider)
    }

    pub fn resolve_alias(&self, value: &str) -> Option<ProviderId> {
        kernel::resolve_alias(value)
    }

    pub fn resolve_model_provider_id(&self, value: &str) -> Option<ProviderId> {
        kernel::resolve_model_provider_id(value)
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &ProviderImplementationDescriptor> {
        self.descriptors.iter()
    }

    pub fn descriptors(&self) -> &[ProviderImplementationDescriptor] {
        &self.descriptors
    }
}

pub fn provider_implementation_registry() -> &'static ProviderImplementationRegistry {
    static REGISTRY: LazyLock<ProviderImplementationRegistry> = LazyLock::new(|| {
        let descriptors = kernel::builtin_registrations()
            .iter()
            .copied()
            .map(|registration| ProviderImplementationDescriptor {
                adapter: registration.adapter,
                translator: registration.translator,
                registration,
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        ProviderImplementationRegistry { descriptors }
    });
    &REGISTRY
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_registry_keeps_descriptor_and_alias_contracts() {
        use ProviderCapabilityStatus::{Native, Passthrough, Translated};
        use ProviderId::{Anthropic, Copilot, DeepSeek, Gemini, Kiro, Local, OpenAi, OpenCode};
        use ProviderWireFormat::{GeminiGenerateContent, OpenAiChatCompletions, OpenAiResponses};

        let registry = provider_implementation_registry();
        let descriptors = registry
            .iter()
            .map(|entry| {
                (
                    entry.provider(),
                    entry.upstream_request_format(),
                    entry.supports_model_fallback(),
                    entry.supported_endpoints().len(),
                    entry.capability_status(ProviderEndpoint::Responses),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            descriptors,
            [
                (OpenAi, OpenAiResponses, false, 8, Native),
                (Anthropic, OpenAiChatCompletions, true, 5, Translated),
                (Copilot, OpenAiResponses, true, 5, Native),
                (DeepSeek, OpenAiChatCompletions, true, 5, Translated),
                (Gemini, GeminiGenerateContent, true, 6, Translated),
                (Kiro, ProviderWireFormat::Passthrough, false, 5, Translated),
                (Local, OpenAiResponses, false, 11, Passthrough),
                (OpenCode, OpenAiResponses, false, 1, Passthrough),
            ]
        );
        assert_eq!(registry.resolve_alias("  OPENAI-compatible "), Some(OpenAi));
        assert_eq!(registry.resolve_alias("claude"), Some(Anthropic));
        assert_eq!(registry.resolve_alias("OpenCode"), Some(OpenCode));
        assert_eq!(registry.resolve_model_provider_id("opencode"), None);
        assert_eq!(
            registry.resolve_model_provider_id("prodex-opencode"),
            Some(OpenCode)
        );
        assert_eq!(registry.resolve_alias("github_copilot"), Some(Copilot));
        assert_eq!(registry.resolve_alias("google"), Some(Gemini));
        assert_eq!(registry.resolve_alias("prodex-openai-governed-http"), None);
        assert_eq!(
            registry.resolve_model_provider_id("prodex-openai-governed-http"),
            Some(OpenAi)
        );
        assert_eq!(registry.resolve_alias("prodex-gemini"), None);
        assert_eq!(
            registry.resolve_model_provider_id("prodex-gemini"),
            Some(Gemini)
        );
        assert_eq!(
            registry.resolve_model_provider_id("prodex-local"),
            Some(Local)
        );
        assert_eq!(registry.resolve_model_provider_id("unknown"), None);
        let gemini = registry
            .get(Gemini)
            .and_then(ProviderImplementationDescriptor::runtime_metadata)
            .expect("Gemini runtime metadata should come from the kernel registry");
        assert_eq!(gemini.display_name, "Google Gemini");
        assert_eq!(gemini.default_context_window, 1_048_576);
        assert!(gemini.image_generation_enabled);
    }
}
