use super::super::chat_compatible_rewrite::RuntimeChatCompatibleSseReader;
use super::super::deepseek_rewrite::{
    RuntimeDeepSeekPendingRequest, runtime_deepseek_chat_buffered_response_parts,
};
use super::super::local_rewrite::{RUNTIME_LOCAL_REWRITE_PROFILE, RuntimeLocalRewriteProxyShared};
use super::super::local_rewrite_copilot::{
    RuntimeCopilotBindingRecorder, RuntimeCopilotResponsesSseBindingReader,
    runtime_copilot_remember_bindings_from_responses_body,
};
use super::super::local_rewrite_rate_limits::{
    append_binary_rate_limit_headers, append_text_rate_limit_headers,
    runtime_deepseek_codex_rate_limit_headers, runtime_provider_codex_rate_limit_headers,
};
use super::super::local_rewrite_request::RuntimeLocalRewriteRequest;
use super::super::provider_bridge::{
    RuntimeProviderBridgeKind, runtime_provider_log_stream_conformance,
    runtime_provider_stream_event_conformance_result,
};
use super::super::provider_sse_reader::RuntimeProviderSseObserver;
use super::runtime_local_rewrite_invalid_response;
use crate::{
    RuntimeProxyRequest, RuntimeStreamingResponse, build_runtime_proxy_response_from_parts,
};
use std::io::{Cursor, Read};
use std::sync::Arc;

pub(super) struct RuntimeChatCompatibleRewriteContext<'a> {
    pub(super) status: u16,
    pub(super) content_type: &'a str,
    pub(super) upstream_headers: reqwest::header::HeaderMap,
    pub(super) prefix: Vec<u8>,
    pub(super) shared: &'a RuntimeLocalRewriteProxyShared,
    pub(super) captured: &'a RuntimeProxyRequest,
    pub(super) provider_kind: RuntimeProviderBridgeKind,
    pub(super) binding_recorder: Option<RuntimeCopilotBindingRecorder>,
    pub(super) pending_request: RuntimeDeepSeekPendingRequest,
}

pub(super) fn respond_runtime_chat_compatible_rewrite(
    request_id: u64,
    request: RuntimeLocalRewriteRequest,
    response: Box<dyn Read + Send>,
    context: RuntimeChatCompatibleRewriteContext<'_>,
) {
    let RuntimeChatCompatibleRewriteContext {
        status,
        content_type,
        upstream_headers,
        prefix,
        shared,
        captured,
        provider_kind,
        binding_recorder,
        pending_request,
    } = context;
    let conversations = shared.deepseek_conversations_for_request(captured);
    let rate_limit_headers = if provider_kind == RuntimeProviderBridgeKind::DeepSeek {
        runtime_deepseek_codex_rate_limit_headers(&upstream_headers)
    } else {
        runtime_provider_codex_rate_limit_headers(provider_kind, &upstream_headers)
    };
    let conversation_messages = pending_request.messages;
    let response_metadata = pending_request.response_metadata;
    if content_type.contains("text/event-stream") {
        let mut headers = vec![(
            "content-type".to_string(),
            "text/event-stream; charset=utf-8".to_string(),
        )];
        append_text_rate_limit_headers(&mut headers, rate_limit_headers);
        // Gemini's native conformance translator expects GenerateContent chunks.
        let observer = (provider_kind != RuntimeProviderBridgeKind::Gemini).then(
            || -> RuntimeProviderSseObserver {
                let shared = shared.runtime_shared.clone();
                Arc::new(move |value| {
                    let body = format!("data: {value}\n\n");
                    let result = runtime_provider_stream_event_conformance_result(
                        provider_kind,
                        body.as_bytes(),
                    );
                    runtime_provider_log_stream_conformance(
                        &shared,
                        request_id,
                        provider_kind,
                        &result,
                    );
                })
            },
        );
        let response: Box<dyn Read + Send> = if prefix.is_empty() {
            Box::new(response)
        } else {
            Box::new(Cursor::new(prefix).chain(response))
        };
        let reader = RuntimeChatCompatibleSseReader::new_with_provider_and_observer(
            response,
            provider_kind,
            request_id,
            conversation_messages,
            response_metadata,
            conversations.clone(),
            observer,
        );
        let body: Box<dyn Read + Send> = if let Some(binding_recorder) = binding_recorder {
            Box::new(RuntimeCopilotResponsesSseBindingReader::new(
                reader,
                Some(binding_recorder),
            ))
        } else {
            Box::new(reader)
        };
        let streaming = RuntimeStreamingResponse {
            status,
            headers,
            body,
            request_id,
            profile_name: RUNTIME_LOCAL_REWRITE_PROFILE.to_string(),
            log_path: shared.runtime_shared.log_path.clone(),
            shared: shared.runtime_shared.clone(),
            _inflight_guard: None,
        };
        let _ = request.stream(streaming);
        return;
    }

    let response = runtime_deepseek_chat_buffered_response_parts(
        provider_kind,
        status,
        response,
        request_id,
        conversation_messages,
        response_metadata,
        &conversations,
        &shared.runtime_shared,
    )
    .map(|mut parts| {
        runtime_copilot_remember_bindings_from_responses_body(
            binding_recorder.as_ref(),
            &parts.body,
        );
        append_binary_rate_limit_headers(&mut parts.headers, rate_limit_headers);
        build_runtime_proxy_response_from_parts(parts)
    })
    .unwrap_or_else(|err| runtime_local_rewrite_invalid_response(request_id, shared, &err));
    let _ = request.respond(response);
}
