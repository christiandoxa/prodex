use super::{provider_declares_passthrough, unsupported_endpoint_result};
use crate::translator::{
    ProviderParamSupport, ProviderTransformInput, ProviderTransformResult, ProviderTranslator,
    ProviderUnsupportedReason,
};
use crate::{ProviderEndpoint, ProviderId, ProviderWireFormat, provider_supported_endpoints};

#[derive(Clone, Copy)]
pub struct PassthroughTranslator {
    provider: ProviderId,
}

impl PassthroughTranslator {
    pub const fn new(provider: ProviderId) -> Self {
        Self { provider }
    }

    fn transform_body(
        &self,
        input: ProviderTransformInput,
        from_format: ProviderWireFormat,
        to_format: ProviderWireFormat,
    ) -> ProviderTransformResult {
        if !provider_declares_passthrough(self.provider, input.endpoint, from_format, to_format) {
            return unsupported_endpoint_result(
                self.provider,
                input.endpoint,
                from_format,
                to_format,
            );
        }
        ProviderTransformResult::lossless(
            self.provider,
            input.endpoint,
            from_format,
            to_format,
            input.body,
        )
    }
}

impl ProviderTranslator for PassthroughTranslator {
    fn provider(&self) -> ProviderId {
        self.provider
    }

    fn client_wire_format(&self) -> ProviderWireFormat {
        ProviderWireFormat::OpenAiResponses
    }

    fn upstream_wire_format(&self) -> ProviderWireFormat {
        ProviderWireFormat::OpenAiResponses
    }

    fn supported_params(&self, endpoint: ProviderEndpoint, _model: &str) -> ProviderParamSupport {
        if provider_supported_endpoints(self.provider).contains(&endpoint) {
            ProviderParamSupport::full()
        } else {
            ProviderParamSupport {
                supported: false,
                unsupported: vec![ProviderUnsupportedReason {
                    field: endpoint.label().to_string(),
                    reason: format!(
                        "{} does not expose {}",
                        self.provider.label(),
                        endpoint.label()
                    ),
                }],
            }
        }
    }

    fn transform_request(&self, input: ProviderTransformInput) -> ProviderTransformResult {
        self.transform_body(
            input,
            self.client_wire_format(),
            self.upstream_wire_format(),
        )
    }

    fn transform_response(&self, input: ProviderTransformInput) -> ProviderTransformResult {
        self.transform_body(
            input,
            self.upstream_wire_format(),
            self.client_wire_format(),
        )
    }

    fn transform_stream_event(&self, input: ProviderTransformInput) -> ProviderTransformResult {
        self.transform_body(
            input,
            self.upstream_wire_format(),
            self.client_wire_format(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passthrough_transform_preserves_each_direction_and_rejects_undeclared_endpoints() {
        let provider = ProviderId::OpenCode;
        let endpoint = ProviderEndpoint::Responses;
        let translator = PassthroughTranslator::new(provider);
        let body = br#"{"id":"synthetic-response"}"#.to_vec();
        let expected = ProviderTransformResult::lossless(
            provider,
            endpoint,
            ProviderWireFormat::OpenAiResponses,
            ProviderWireFormat::OpenAiResponses,
            body.clone(),
        );

        assert_eq!(
            translator.transform_request(ProviderTransformInput::new(endpoint, body.clone())),
            expected
        );
        assert_eq!(
            translator.transform_response(ProviderTransformInput::new(endpoint, body.clone())),
            expected
        );
        assert_eq!(
            translator.transform_stream_event(ProviderTransformInput::new(endpoint, body)),
            expected
        );

        let endpoint = ProviderEndpoint::Models;
        assert_eq!(
            translator.transform_stream_event(ProviderTransformInput::new(endpoint, b"{}")),
            ProviderTransformResult::unsupported(
                provider,
                endpoint,
                ProviderWireFormat::OpenAiResponses,
                ProviderWireFormat::OpenAiResponses,
                "opencode translator does not support models",
            )
        );
    }
}
