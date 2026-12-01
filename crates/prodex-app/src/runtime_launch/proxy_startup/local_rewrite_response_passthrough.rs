use super::super::local_rewrite::RuntimeLocalRewriteProxyShared;
use super::super::local_rewrite_copilot::{
    RuntimeCopilotBindingRecorder, runtime_copilot_remember_bindings_from_responses_body,
};
use super::super::local_rewrite_request::RuntimeLocalRewriteRequest;
use super::runtime_local_rewrite_buffered_response_parts;
use super::runtime_local_rewrite_invalid_response;
use crate::{RuntimeStreamingResponse, build_runtime_proxy_response_from_parts};
use std::io::Read;

#[allow(clippy::too_many_arguments)]
pub(super) fn respond_runtime_passthrough_rewrite(
    request_id: u64,
    request: RuntimeLocalRewriteRequest,
    response: Box<dyn Read + Send>,
    status: u16,
    text_headers: Vec<(String, String)>,
    headers: Vec<(String, Vec<u8>)>,
    shared: &RuntimeLocalRewriteProxyShared,
    profile_name: String,
    stream: bool,
    binding_recorder: Option<RuntimeCopilotBindingRecorder>,
) {
    if stream {
        let streaming = RuntimeStreamingResponse {
            status,
            headers: text_headers,
            body: response,
            request_id,
            profile_name,
            log_path: shared.runtime_shared.log_path.clone(),
            shared: shared.runtime_shared.clone(),
            _inflight_guard: None,
        };
        let _ = request.stream(streaming);
        return;
    }

    let response = runtime_local_rewrite_buffered_response_parts(status, headers, response)
        .map(|parts| {
            runtime_copilot_remember_bindings_from_responses_body(
                binding_recorder.as_ref(),
                &parts.body,
            );
            build_runtime_proxy_response_from_parts(parts)
        })
        .unwrap_or_else(|err| runtime_local_rewrite_invalid_response(request_id, shared, &err));
    let _ = request.respond(response);
}
