use super::super::chat_compatible_request::runtime_provider_chat_compatible_request;
use super::super::chat_compatible_rewrite::{
    RuntimeChatCompatibleConversationStore, RuntimeDeepSeekRewriteOptions,
};
use super::super::provider_bridge::RuntimeProviderBridgeKind;
use super::RuntimeGeminiTranslatedRequest;
use anyhow::{Context, Result, bail};
use prodex_provider_core::{
    PRODEX_GEMINI_DEFAULT_MODEL as GEMINI_DEFAULT_MODEL, ProviderEndpoint, ProviderId,
    ProviderTransformInput, ProviderTransformResult,
    gemini_provider_core_generation_config_from_request, provider_translator,
};
use prodex_provider_spi::ProviderStreamMode;

mod gemini_request_chat_source;
use gemini_request_chat_source::runtime_gemini_chat_source_request;

pub(in super::super) fn runtime_gemini_generate_request_body(
    body: &[u8],
    conversations: &RuntimeChatCompatibleConversationStore,
    stream_mode: ProviderStreamMode,
    project_id: Option<&str>,
    thinking_budget_tokens: Option<u64>,
    conformance: Option<ProviderTransformResult>,
) -> Result<RuntimeGeminiTranslatedRequest> {
    let original: serde_json::Value =
        serde_json::from_slice(body).context("failed to parse Codex Responses request JSON")?;

    // Keep the conversation projection needed by continuation/affinity bookkeeping,
    // but make provider-core the single request-translation authority.
    let chat_source = runtime_gemini_chat_source_request(&original);
    let (_, pending) = runtime_provider_chat_compatible_request(
        &chat_source,
        conversations,
        RuntimeProviderBridgeKind::Gemini,
        GEMINI_DEFAULT_MODEL,
        true,
        RuntimeDeepSeekRewriteOptions::default(),
    )?;

    // Request headers affect continuation metadata, which is separate from the body.
    let translated = conformance
        .filter(|result| result.endpoint == ProviderEndpoint::Responses)
        .unwrap_or_else(|| {
            provider_translator(ProviderId::Gemini).transform_request(ProviderTransformInput::new(
                ProviderEndpoint::Responses,
                body.to_vec(),
            ))
        });
    let transform_status = prodex_provider_core::TransformStatus::from(&translated.loss);
    if let Some(reason) = transform_status.reason() {
        bail!("Gemini request translation failed: {reason}");
    }
    let translated_body = translated
        .body
        .context("Gemini request translation returned no body")?;
    let mut envelope: serde_json::Value = serde_json::from_slice(&translated_body)
        .context("Gemini request translation returned invalid JSON")?;
    let model = envelope
        .get("model")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(GEMINI_DEFAULT_MODEL)
        .to_string();

    if let Some(budget) = thinking_budget_tokens
        && let Some(request) = envelope
            .get_mut("request")
            .and_then(serde_json::Value::as_object_mut)
    {
        let generation_config = gemini_provider_core_generation_config_from_request(
            &original,
            &original,
            &model,
            Some(budget),
        )
        .map_err(anyhow::Error::msg)
        .context("failed to translate Gemini generation config")?;
        request.insert("generationConfig".to_string(), generation_config);
    }

    if let Some(object) = envelope.as_object_mut() {
        object.insert("project".to_string(), serde_json::Value::from(project_id));
    }

    Ok(RuntimeGeminiTranslatedRequest {
        body: serde_json::to_vec(&envelope)
            .context("failed to serialize Gemini generateContent request JSON")?,
        messages: pending.messages,
        model,
        stream: stream_mode == ProviderStreamMode::Streaming,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn gemini_code_assist_preserves_quota_options_and_conversation() {
        let body = br#"{"model":"gemini-2.5-pro","stream":false,"input":"fixture request"}"#;
        let mut input = ProviderTransformInput::new(ProviderEndpoint::Responses, body.to_vec());
        input
            .headers
            .insert("session_id".into(), "fixture-session".into());
        let conformance = provider_translator(ProviderId::Gemini).transform_request(input);
        assert_eq!(
            conformance.metadata["continuation"]["session_id"],
            "fixture-session"
        );

        let translated = runtime_gemini_generate_request_body(
            body,
            &RuntimeChatCompatibleConversationStore::default(),
            ProviderStreamMode::Streaming,
            Some("fixture-project"),
            Some(1024),
            Some(conformance),
        )
        .unwrap();

        let envelope: serde_json::Value = serde_json::from_slice(&translated.body).unwrap();
        assert_eq!(envelope["project"], "fixture-project");
        assert_eq!(
            envelope["request"]["contents"][0]["parts"][0]["text"],
            "fixture request"
        );
        assert_eq!(
            envelope["request"]["generationConfig"]["thinkingConfig"]["thinkingBudget"],
            1024
        );
        assert_eq!(
            translated.messages,
            [json!({"role":"user","content":"fixture request"})]
        );
        assert!(translated.stream);
    }
}
