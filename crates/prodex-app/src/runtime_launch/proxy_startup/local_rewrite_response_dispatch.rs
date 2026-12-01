use super::super::local_rewrite::{RUNTIME_LOCAL_REWRITE_PROFILE, RuntimeLocalRewriteProxyShared};
use super::super::local_rewrite_copilot::{
    RuntimeCopilotRequestContext, RuntimeCopilotResponsesSseBindingReader,
};
use super::super::local_rewrite_gemini::RuntimeGeminiRequestContext;
use super::super::local_rewrite_request::RuntimeLocalRewriteRequest;
use super::super::local_rewrite_upstream::{
    RuntimeLocalRewriteLiveResponse, runtime_local_rewrite_remember_accepted_binding,
};
use super::local_rewrite_response_anthropic_messages::{
    RuntimeAnthropicMessagesRewriteContext, respond_runtime_anthropic_messages_rewrite,
};
use super::local_rewrite_response_chat_compatible::{
    RuntimeChatCompatibleRewriteContext, respond_runtime_chat_compatible_rewrite,
};
use super::local_rewrite_response_gemini::{
    RuntimeGeminiRewriteContext, respond_runtime_gemini_rewrite,
};
use super::local_rewrite_response_passthrough::respond_runtime_passthrough_rewrite;
use crate::RuntimeProxyRequest;
use crate::runtime_launch::proxy_startup::provider_bridge::{
    RuntimeProviderBridgeKind, RuntimeProviderRouteKind, runtime_provider_route_kind,
};
use runtime_proxy_crate::path_without_query;
use std::io::{Cursor, Read};

pub(super) fn respond_runtime_local_rewrite_live_response(
    request_id: u64,
    request: RuntimeLocalRewriteRequest,
    live_response: RuntimeLocalRewriteLiveResponse,
    gemini_context: Option<RuntimeGeminiRequestContext>,
    copilot_context: Option<RuntimeCopilotRequestContext>,
    captured: &RuntimeProxyRequest,
    shared: &RuntimeLocalRewriteProxyShared,
) {
    let RuntimeLocalRewriteLiveResponse {
        prefix,
        status,
        headers: upstream_headers,
        body,
        native_anthropic_messages,
        mut chat_compatible_request,
        mut accepted_binding_recorder,
        accepted_binding,
        ..
    } = live_response;
    let headers = runtime_proxy_crate::runtime_forward_binary_response_headers(
        upstream_headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_bytes())),
    );
    let text_headers = runtime_proxy_crate::runtime_forward_text_response_headers(
        upstream_headers
            .iter()
            .filter_map(|(name, value)| value.to_str().ok().map(|value| (name.as_str(), value))),
    );
    let content_type = upstream_headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let is_sse = content_type.contains("text/event-stream");
    let mut response = body
        .expect("live response body should be present before dispatch")
        .into_reader();
    // Precommit keeps inspected bytes apart from the continuation reader.
    if !prefix.is_empty() {
        response = Box::new(Cursor::new(prefix).chain(response));
    }
    if let Some(binding_acceptance) = copilot_context
        .as_ref()
        .and_then(|context| context.binding_acceptance.as_ref())
    {
        binding_acceptance();
    }
    if let Some(binding) = accepted_binding.as_ref() {
        let _ = runtime_local_rewrite_remember_accepted_binding(
            shared,
            &binding.identity,
            binding.previous_response_id.as_deref(),
            binding.turn_state.as_deref(),
            binding.session_id.as_deref(),
        );
    }
    // Record the Responses IDs after Chat translation, not the raw Chat frames.
    let translated_binding_recorder = if chat_compatible_request.is_some()
        && shared.provider.bridge_kind() == RuntimeProviderBridgeKind::OpenAiResponses
    {
        accepted_binding_recorder.take()
    } else {
        None
    };
    let mut buffered_binding_recorder = None;
    if let Some(binding_recorder) = accepted_binding_recorder {
        if is_sse {
            response = Box::new(RuntimeCopilotResponsesSseBindingReader::new(
                response,
                Some(binding_recorder),
            ));
        } else {
            buffered_binding_recorder = Some(binding_recorder);
        }
    }

    let responses_provider = ((200..300).contains(&status)
        && matches!(
            runtime_provider_route_kind(path_without_query(&captured.path_and_query)),
            Some(RuntimeProviderRouteKind::Responses)
        ))
    .then(|| shared.provider.bridge_kind());
    match responses_provider {
        Some(RuntimeProviderBridgeKind::OpenAiResponses) if chat_compatible_request.is_some() => {
            respond_runtime_chat_compatible_rewrite(
                request_id,
                request,
                response,
                RuntimeChatCompatibleRewriteContext {
                    status,
                    content_type: &content_type,
                    upstream_headers: upstream_headers.clone(),
                    shared,
                    captured,
                    provider_kind: RuntimeProviderBridgeKind::OpenAiResponses,
                    binding_recorder: translated_binding_recorder,
                    pending_request: chat_compatible_request.take().unwrap_or_default(),
                },
            );
            return;
        }
        Some(
            provider_kind @ (RuntimeProviderBridgeKind::DeepSeek
            | RuntimeProviderBridgeKind::Anthropic),
        ) => {
            if native_anthropic_messages {
                respond_runtime_anthropic_messages_rewrite(
                    request_id,
                    request,
                    response,
                    RuntimeAnthropicMessagesRewriteContext {
                        status,
                        content_type: &content_type,
                        upstream_headers: upstream_headers.clone(),
                        shared,
                        captured,
                        provider_kind,
                        pending_request: chat_compatible_request.take().unwrap_or_default(),
                        binding_recorder: buffered_binding_recorder.take(),
                    },
                );
            } else {
                respond_runtime_chat_compatible_rewrite(
                    request_id,
                    request,
                    response,
                    RuntimeChatCompatibleRewriteContext {
                        status,
                        content_type: &content_type,
                        upstream_headers: upstream_headers.clone(),
                        shared,
                        captured,
                        provider_kind,
                        binding_recorder: buffered_binding_recorder.take(),
                        pending_request: chat_compatible_request.take().unwrap_or_default(),
                    },
                );
            }
            return;
        }
        Some(RuntimeProviderBridgeKind::Gemini) => {
            if gemini_context.is_none() {
                respond_runtime_chat_compatible_rewrite(
                    request_id,
                    request,
                    response,
                    RuntimeChatCompatibleRewriteContext {
                        status,
                        content_type: &content_type,
                        upstream_headers: upstream_headers.clone(),
                        shared,
                        captured,
                        provider_kind: RuntimeProviderBridgeKind::Gemini,
                        binding_recorder: buffered_binding_recorder.take(),
                        pending_request: chat_compatible_request.take().unwrap_or_default(),
                    },
                );
            } else {
                respond_runtime_gemini_rewrite(
                    request_id,
                    request,
                    response,
                    RuntimeGeminiRewriteContext {
                        status,
                        content_type: &content_type,
                        upstream_headers: upstream_headers.clone(),
                        shared,
                        captured,
                        gemini_context,
                        external_binding_recorder: buffered_binding_recorder.take(),
                    },
                );
            }
            return;
        }
        _ => {}
    }

    let profile_name = if responses_provider == Some(RuntimeProviderBridgeKind::Copilot) {
        let (profile_name, binding_recorder) = copilot_context
            .map(|context| (context.profile_name, context.binding_recorder))
            .unwrap_or_else(|| (RUNTIME_LOCAL_REWRITE_PROFILE.to_string(), None));
        if is_sse {
            response = Box::new(RuntimeCopilotResponsesSseBindingReader::new(
                response,
                binding_recorder,
            ));
        } else {
            buffered_binding_recorder = binding_recorder;
        }
        profile_name
    } else {
        gemini_context
            .map(|context| context.profile_name)
            .or_else(|| copilot_context.map(|context| context.profile_name))
            .unwrap_or_else(|| RUNTIME_LOCAL_REWRITE_PROFILE.to_string())
    };
    respond_runtime_passthrough_rewrite(
        request_id,
        request,
        response,
        status,
        text_headers,
        headers,
        shared,
        profile_name,
        is_sse,
        buffered_binding_recorder,
    );
}
