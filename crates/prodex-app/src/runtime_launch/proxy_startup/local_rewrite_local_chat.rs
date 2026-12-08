//! Host transport for the local-ai launcher's Chat Completions models.
//! Reuse the shared function/custom/namespace and continuation adapters; never
//! drop coding tools or change ordinary Responses/cloud-provider routing.
use super::chat_compatible_rewrite::{
    RuntimeDeepSeekRewriteOptions, runtime_provider_chat_compatible_request_body,
};
use super::deepseek_rewrite::RuntimeDeepSeekPendingRequest;
use super::local_rewrite::{
    RuntimeLocalRewriteLiveResponse, RuntimeLocalRewriteProviderOptions,
    RuntimeLocalRewriteProxyShared, RuntimeLocalRewriteUpstreamResponse,
    RuntimeLocalRewriteUpstreamResult,
};
use super::local_rewrite_compaction_status::{
    LocalCompactionPrefixRequest, ORNITH_RESPONSES_MODEL,
};
use super::local_rewrite_transport::{
    RuntimeLocalRewritePreparedAuth, send_runtime_local_rewrite_prepared_request,
};
use super::provider_bridge::RuntimeProviderBridgeKind;
use crate::RuntimeProxyRequest;
use anyhow::{Context, Result};
use serde_json::value::{RawValue, to_raw_value};
use std::borrow::Cow;
use std::collections::BTreeMap;

pub(super) fn send_local_chat_request(
    request_id: u64,
    request: &RuntimeProxyRequest,
    shared: &RuntimeLocalRewriteProxyShared,
    body: &[u8],
    model: &str,
) -> Result<RuntimeLocalRewriteUpstreamResult> {
    let value: serde_json::Value = serde_json::from_slice(body)?;
    let catalog = prodex_provider_core::render_local_runtime_model_catalog(model, 0, 0)?;
    let effort = value
        .pointer("/reasoning/effort")
        .and_then(serde_json::Value::as_str)
        .or_else(|| catalog["default_reasoning_level"].as_str())
        .context("local model has no reasoning effort")?;
    let supported = catalog["supported_reasoning_levels"]
        .as_array()
        .context("local model has no supported reasoning levels")?;
    if !supported
        .iter()
        .any(|entry| entry["effort"].as_str() == Some(effort))
    {
        return Ok(RuntimeLocalRewriteUpstreamResult {
            response: RuntimeLocalRewriteUpstreamResponse::Buffered(crate::RuntimeHeapTrimmedBufferedResponseParts {
                status: 400,
                headers: vec![("content-type".into(), b"application/json".to_vec())],
                body: serde_json::to_vec(&serde_json::json!({"error": {
                    "type": "invalid_request_error", "code": "unsupported_reasoning_effort",
                    "message": "Local model reasoning effort is unsupported; select low, medium, or xhigh."
                }}))?.into(),
            }),
            gemini_context: None, copilot_context: None,
        });
    }
    // Codex replays a complete transcript on stateless local turns. Looking up an
    // old tool-call cache as well re-inserts reasoning after the tool results,
    // producing an invalid assistant-prefill tail in llama.cpp templates.
    // Delta-only tool replies and opaque response continuations still need their cache.
    let conversations = if is_local_chat_history_replay(shared, request)
        && local_chat_input_is_self_contained(&value)?
    {
        super::deepseek_rewrite::RuntimeDeepSeekConversationStore::default()
    } else {
        shared.deepseek_conversations_for_request(request)
    };
    let mut local_request = value.clone();
    let parallel =
        prodex_provider_core::provider_core_local_chat_parallel_control(&mut local_request)
            .map_err(anyhow::Error::msg)?;
    let translated = runtime_provider_chat_compatible_request_body(
        &serde_json::to_vec(&local_request)?,
        &conversations,
        RuntimeProviderBridgeKind::OpenAiResponses,
        model,
        false,
        RuntimeDeepSeekRewriteOptions::default(),
    )?;
    let mut chat: serde_json::Value = serde_json::from_slice(&translated.body)?;
    chat["reasoning_effort"] = effort.into();
    if let Some(enabled) = parallel {
        chat["parallel_tool_calls"] = enabled.into();
    }
    let messages = chat["messages"]
        .as_array_mut()
        .context("local chat request has no messages")?;
    prodex_provider_core::provider_core_local_chat_system_messages(messages)
        .map_err(anyhow::Error::msg)?;
    let upstream_url = format!(
        "{}/chat/completions",
        shared.upstream_base_url.trim_end_matches('/')
    );
    let response = send_runtime_local_rewrite_prepared_request(
        request_id,
        request,
        shared,
        &upstream_url,
        serde_json::to_vec(&chat)?,
        // Local models must never inherit account credentials from another provider.
        RuntimeLocalRewritePreparedAuth::LocalChat,
    )?;
    Ok(RuntimeLocalRewriteUpstreamResult {
        response: RuntimeLocalRewriteUpstreamResponse::Live(
            RuntimeLocalRewriteLiveResponse::new(response).with_chat_compatible_request(
                RuntimeDeepSeekPendingRequest {
                    messages: translated.messages,
                    response_metadata: translated.response_metadata,
                },
            ),
        ),
        gemini_context: None,
        copilot_context: None,
    })
}

pub(super) fn send_openai_or_local_request(
    request_id: u64,
    request: &RuntimeProxyRequest,
    shared: &RuntimeLocalRewriteProxyShared,
    mut body: Vec<u8>,
    endpoint: prodex_provider_core::ProviderEndpoint,
) -> Result<RuntimeLocalRewriteUpstreamResult> {
    let RuntimeLocalRewriteProviderOptions::OpenAiResponses { api_keys, local } =
        shared.provider.as_ref()
    else {
        anyhow::bail!("application provider dispatch does not match configured adapter")
    };
    let send = |body| {
        super::local_rewrite_upstream::send_runtime_openai_upstream_request(
            request_id, request, shared, body, api_keys, endpoint,
        )
    };
    let mut schemas = None;
    if *local && endpoint == prodex_provider_core::ProviderEndpoint::Responses {
        let model =
            super::provider_bridge::runtime_provider_model_from_body(&body).unwrap_or_default();
        if prodex_kernel::json::local_model_uses_chat_completions(&model)
            .map_err(|error| anyhow::anyhow!("local model protocol selection failed: {error:?}"))?
        {
            return send_local_chat_request(request_id, request, shared, &body, &model);
        }
        body = rewrite_local_agent_context(&body).unwrap_or(body);
        if shared.allow_local_file_access
            && model == ORNITH_RESPONSES_MODEL
            && runtime_proxy_crate::runtime_request_turn_state(request).is_none()
        {
            match shared.compaction_prefix.prepare(&body) {
                Some(LocalCompactionPrefixRequest::Remember(value)) => schemas = Some(value),
                Some(LocalCompactionPrefixRequest::Reuse(rewritten)) => {
                    let result = send(rewritten);
                    if !result
                        .as_ref()
                        .is_ok_and(|response| matches!(response.status(), 400 | 422))
                    {
                        return result;
                    }
                }
                None => {}
            }
        }
    }
    let result = send(body);
    if let Some(schemas) = schemas
        && result
            .as_ref()
            .is_ok_and(|response| (200..300).contains(&response.status()))
    {
        shared.compaction_prefix.remember(schemas);
    }
    result
}

fn rewrite_local_agent_context(body: &[u8]) -> Option<Vec<u8>> {
    let mut fields: BTreeMap<&str, &RawValue> = serde_json::from_slice(body).ok()?;
    let items: Vec<&RawValue> = serde_json::from_str(fields.get("input")?.get()).ok()?;
    let mut changed = false;
    let mut input = Vec::with_capacity(items.len());
    for item in items {
        let message = local_agent_context_message(item);
        changed |= message.is_some();
        input.push(message.map_or(Cow::Borrowed(item), Cow::Owned));
    }
    if !changed {
        return None;
    }
    // Preserve the raw tool schemas and other input items for the engine's prefix cache.
    let input = to_raw_value(&input).ok()?;
    fields.insert("input", &input);
    serde_json::to_vec(&fields).ok()
}

fn local_agent_context_message(item: &RawValue) -> Option<Box<RawValue>> {
    let mut value: serde_json::Value = serde_json::from_str(item.get()).ok()?;
    if value["namespace"].as_str() != Some("agent") {
        return None;
    }
    if value["name"].as_str() == Some("goal_objective")
        && let Some(call_id) = value.get_mut("call_id")
        && call_id.as_str().is_some_and(|id| id.trim().is_empty())
    {
        *call_id = serde_json::Value::Null;
    }
    if !prodex_provider_core::deepseek_provider_core_is_standalone_context_output(&value).ok()? {
        return None;
    }
    // Strict local endpoints require a call ID for tool outputs. Keep Codex's standalone
    // agent context at user privilege using the shared context renderer.
    let messages = prodex_provider_core::deepseek_provider_core_messages_from_responses_request(
        &serde_json::json!({"input":[value]}),
        &[],
        false,
        "Local",
    )
    .ok()??;
    let text = messages.first()?.get("content")?.as_str()?;
    to_raw_value(&serde_json::json!({
        "type":"message", "role":"user",
        "content":[{"type":"input_text", "text":text}]
    }))
    .ok()
}

/// A session ID identifies the persisted transcript, not a remote cache in Chat
/// Completions. Only the explicit local adapter may replay it on its selected URL.
pub(super) fn is_local_chat_history_replay(
    shared: &RuntimeLocalRewriteProxyShared,
    request: &RuntimeProxyRequest,
) -> bool {
    if !shared.allow_local_file_access
        || !matches!(
            shared.provider.as_ref(),
            RuntimeLocalRewriteProviderOptions::OpenAiResponses { local: true, .. }
        )
        || super::local_rewrite_upstream::runtime_local_rewrite_previous_response_id(&request.body)
            .is_some()
        || runtime_proxy_crate::runtime_request_turn_state(request).is_some()
    {
        return false;
    }
    let Some(model) = super::provider_bridge::runtime_provider_model_from_body(&request.body)
    else {
        return false;
    };
    prodex_kernel::json::local_model_uses_chat_completions(&model).unwrap_or(false)
}

/// The compiled classifier owns input kinds; this host check only decides whether
/// persisted tool-call cache lookup is necessary for the supplied JSON records.
fn local_chat_input_is_self_contained(value: &serde_json::Value) -> Result<bool> {
    use prodex_kernel::rich::{DeepSeekReplayItemKind, deepseek_replay_item_kind};
    let Some(input) = value.get("input") else {
        return Ok(false);
    };
    if input.is_string() {
        return Ok(true);
    }
    let Some(items) = input.as_array() else {
        return Ok(false);
    };
    let mut calls = std::collections::BTreeSet::new();
    let mut outputs = Vec::new();
    for item in items {
        // /goal and other native context records have no originating tool call.
        // Their item IDs must not make a full transcript appear delta-only.
        if prodex_provider_core::deepseek_provider_core_is_standalone_context_output(item)
            .map_err(anyhow::Error::msg)?
        {
            continue;
        }
        let id = item
            .get("call_id")
            .or_else(|| item.get("tool_call_id"))
            .or_else(|| item.get("id"))
            .and_then(serde_json::Value::as_str);
        match deepseek_replay_item_kind(item.get("type").and_then(serde_json::Value::as_str)) {
            Ok(DeepSeekReplayItemKind::Call | DeepSeekReplayItemKind::McpCall) => {
                if let Some(id) = id {
                    calls.insert(id);
                }
            }
            Ok(DeepSeekReplayItemKind::Output) => outputs.push(id),
            Ok(_) => {}
            Err(_) => return Ok(false),
        }
    }
    Ok(outputs
        .into_iter()
        .all(|id| id.is_some_and(|id| calls.contains(id))))
}
