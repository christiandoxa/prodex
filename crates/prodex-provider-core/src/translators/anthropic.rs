use crate::translator::{
    ProviderParamSupport, ProviderTransformInput, ProviderTransformResult, ProviderTranslator,
    ProviderUnsupportedReason,
};
use crate::translators::openai_chat_compat::{
    responses_chat_compat_supported_params, translate_chat_response_to_responses,
    translate_chat_stream_event_to_responses, translate_responses_request_to_chat,
};
use crate::translators::{provider_declares_passthrough, unsupported_endpoint_result};
use crate::{ProviderEndpoint, ProviderId, ProviderWireFormat, provider_supported_endpoints};
use prodex_mojo_core::rich::{AnthropicRequestKernelInput, anthropic_request_kernel};
use serde_json::Value;

#[path = "anthropic/messages.rs"]
mod messages;

#[derive(Clone, Copy)]
pub struct AnthropicTranslator;

#[derive(Clone, Copy)]
pub struct AnthropicMessagesTranslator;

pub(super) fn anthropic_wire_bytes(
    input: AnthropicRequestKernelInput<'_>,
) -> Result<Vec<u8>, String> {
    anthropic_request_kernel(input)
        .map_err(|error| format!("Anthropic request kernel failed: {error:?}"))
}

pub(super) fn anthropic_wire_value(
    input: AnthropicRequestKernelInput<'_>,
) -> Result<Value, String> {
    let body = anthropic_wire_bytes(input)?;
    serde_json::from_slice(&body)
        .map_err(|error| format!("Anthropic request kernel returned invalid JSON: {error}"))
}

pub fn translate_openai_chat_request_to_anthropic_messages(
    input: ProviderTransformInput,
) -> ProviderTransformResult {
    messages::translate_chat_request_to_anthropic(input)
}

/// Converts one Anthropic web-search result content block to Responses sources.
pub fn anthropic_web_search_result_sources(block: &Value) -> Result<Vec<Value>, String> {
    messages::anthropic_web_search_result_sources(block)
}

/// Shapes one live Anthropic web-search call item for Responses output.
pub fn anthropic_web_search_stream_item(
    id: &str,
    input_json: &str,
    sources: &[Value],
    in_progress: bool,
) -> Result<Value, String> {
    messages::anthropic_web_search_stream_item(id, input_json, sources, in_progress)
}

impl ProviderTranslator for AnthropicTranslator {
    fn provider(&self) -> ProviderId {
        ProviderId::Anthropic
    }

    fn client_wire_format(&self) -> ProviderWireFormat {
        ProviderWireFormat::OpenAiResponses
    }

    fn upstream_wire_format(&self) -> ProviderWireFormat {
        // ponytail: reuse the shared chat-compat path for Responses; add provider-specific endpoints only when they diverge.
        ProviderWireFormat::OpenAiChatCompletions
    }

    fn supported_params(&self, endpoint: ProviderEndpoint, _model: &str) -> ProviderParamSupport {
        if endpoint == ProviderEndpoint::Responses {
            return responses_chat_compat_supported_params(self.provider());
        }
        if provider_supported_endpoints(self.provider()).contains(&endpoint) {
            ProviderParamSupport::full()
        } else {
            ProviderParamSupport {
                supported: false,
                unsupported: vec![ProviderUnsupportedReason {
                    field: endpoint.label().to_string(),
                    reason: format!(
                        "{} does not expose {}",
                        self.provider().label(),
                        endpoint.label()
                    ),
                }],
            }
        }
    }

    fn transform_request(&self, input: ProviderTransformInput) -> ProviderTransformResult {
        if input.endpoint == ProviderEndpoint::Responses {
            translate_responses_request_to_chat(ProviderId::Anthropic, input, "auto")
        } else if provider_declares_passthrough(
            self.provider(),
            input.endpoint,
            self.client_wire_format(),
            self.upstream_wire_format(),
        ) {
            ProviderTransformResult::lossless(
                self.provider(),
                input.endpoint,
                self.client_wire_format(),
                self.upstream_wire_format(),
                input.body,
            )
        } else {
            unsupported_endpoint_result(
                self.provider(),
                input.endpoint,
                self.client_wire_format(),
                self.upstream_wire_format(),
            )
        }
    }

    fn transform_response(&self, input: ProviderTransformInput) -> ProviderTransformResult {
        if input.endpoint == ProviderEndpoint::Responses {
            translate_chat_response_to_responses(ProviderId::Anthropic, input)
        } else if provider_declares_passthrough(
            self.provider(),
            input.endpoint,
            self.upstream_wire_format(),
            self.client_wire_format(),
        ) {
            ProviderTransformResult::lossless(
                self.provider(),
                input.endpoint,
                self.upstream_wire_format(),
                self.client_wire_format(),
                input.body,
            )
        } else {
            unsupported_endpoint_result(
                self.provider(),
                input.endpoint,
                self.upstream_wire_format(),
                self.client_wire_format(),
            )
        }
    }

    fn transform_stream_event(&self, input: ProviderTransformInput) -> ProviderTransformResult {
        if input.endpoint == ProviderEndpoint::Responses {
            translate_chat_stream_event_to_responses(ProviderId::Anthropic, input)
        } else if provider_declares_passthrough(
            self.provider(),
            input.endpoint,
            self.upstream_wire_format(),
            self.client_wire_format(),
        ) {
            ProviderTransformResult::lossless(
                self.provider(),
                input.endpoint,
                self.upstream_wire_format(),
                self.client_wire_format(),
                input.body,
            )
        } else {
            unsupported_endpoint_result(
                self.provider(),
                input.endpoint,
                self.upstream_wire_format(),
                self.client_wire_format(),
            )
        }
    }
}

impl ProviderTranslator for AnthropicMessagesTranslator {
    fn provider(&self) -> ProviderId {
        ProviderId::Anthropic
    }

    fn client_wire_format(&self) -> ProviderWireFormat {
        ProviderWireFormat::OpenAiResponses
    }

    fn upstream_wire_format(&self) -> ProviderWireFormat {
        ProviderWireFormat::AnthropicMessages
    }

    fn supported_params(&self, endpoint: ProviderEndpoint, _model: &str) -> ProviderParamSupport {
        if endpoint == ProviderEndpoint::Responses {
            return responses_chat_compat_supported_params(self.provider());
        }
        ProviderParamSupport {
            supported: false,
            unsupported: vec![ProviderUnsupportedReason {
                field: endpoint.label().to_string(),
                reason: format!(
                    "{} native Messages translator does not expose {}",
                    self.provider().label(),
                    endpoint.label()
                ),
            }],
        }
    }

    fn transform_request(&self, input: ProviderTransformInput) -> ProviderTransformResult {
        messages::translate_responses_request_to_anthropic(input)
    }

    fn transform_response(&self, input: ProviderTransformInput) -> ProviderTransformResult {
        messages::translate_anthropic_response_to_responses(input)
    }

    fn transform_stream_event(&self, input: ProviderTransformInput) -> ProviderTransformResult {
        messages::translate_anthropic_stream_event_to_responses(input)
    }
}
