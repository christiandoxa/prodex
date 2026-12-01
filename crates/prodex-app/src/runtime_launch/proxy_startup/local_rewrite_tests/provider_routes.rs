use super::super::local_rewrite::start_runtime_local_rewrite_proxy_with_file_access;
use super::super::local_rewrite_gemini_compact::runtime_gemini_local_compact_response_parts;
use super::{
    AppState, RuntimeLocalRewriteProviderOptions, RuntimeLocalRewriteProxyStartOptions,
    TestUpstream, app_paths_for_root, temp_root,
};
use crate::{RuntimeConfig, RuntimeGeminiModelResolution, RuntimeGeminiProviderAuth};
use std::sync::Arc;
use std::time::Duration;

#[test]
fn translated_provider_remote_compact_uses_local_emulation() {
    let parts = runtime_gemini_local_compact_response_parts(
        br#"{"model":"test-model","input":[{"type":"message","role":"user","content":[{"type":"input_text","text":"retain this context"}]}]}"#,
    );
    let body: serde_json::Value = serde_json::from_slice(&parts.body).unwrap();

    assert_eq!(parts.status, 200);
    assert!(
        body["output"][0]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("retain this context")
    );
}

#[test]
fn gemini_chat_stream_uses_only_chat_conformance() {
    let paths = app_paths_for_root(temp_root("gemini-chat-stream-conformance"));
    let mut config = RuntimeConfig::from_env_policy_and_cli(&paths).unwrap();
    config.log_dir = paths.root.join("logs");
    let upstream = TestUpstream::start_with_responses(
        vec![200],
        "text/event-stream",
        concat!(
            "data: {\"id\":\"chatcmpl_fixture\",\"model\":\"gemini-2.5-pro\",",
            "\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"fixture reply\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_fixture\",",
            "\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        ),
    );
    let proxy = start_runtime_local_rewrite_proxy_with_file_access(
        RuntimeLocalRewriteProxyStartOptions {
            paths: &paths,
            state: &AppState::default(),
            upstream_base_url: format!("http://{}/v1beta", upstream.addr),
            provider: RuntimeLocalRewriteProviderOptions::Gemini {
                auth: RuntimeGeminiProviderAuth::ApiKeys {
                    api_keys: vec!["fixture-gemini-key".to_string()],
                },
                thinking_budget_tokens: None,
                model_resolution: RuntimeGeminiModelResolution,
            },
            upstream_no_proxy: true,
            smart_context_enabled: false,
            presidio_redaction_enabled: false,
            model_context_window_tokens: None,
            preferred_listen_addr: None,
        },
        Arc::new(config),
        false,
    )
    .unwrap();
    let response = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
        .post(format!("http://{}/v1/responses", proxy.listen_addr))
        .json(&serde_json::json!({
            "model": "gemini-2.5-pro",
            "input": "hello",
            "stream": true,
        }))
        .send()
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .unwrap();
    let log = crate::read_runtime_proxy_test_log(&proxy.log_path);
    drop(proxy);
    std::fs::remove_dir_all(&paths.root).unwrap();

    assert!(response.contains("\"delta\":\"fixture reply\""));
    assert!(response.contains("event: response.completed"));
    assert!(log.contains("local_rewrite_gemini_openai_compatible"));
    assert!(!log.contains("local_rewrite_provider_conformance_stream"));
}
