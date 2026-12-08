use super::super::local_rewrite::start_runtime_local_rewrite_proxy_with_file_access;
use super::super::local_rewrite_gemini_compact::runtime_gemini_local_compact_response_parts;
use super::{
    AppState, RuntimeLocalRewriteProviderOptions, RuntimeLocalRewriteProxyStartOptions,
    TestUpstream, app_paths_for_root, temp_root,
};
use crate::{
    AppPaths, RuntimeConfig, RuntimeDeepSeekWebSearchMode, RuntimeGeminiProviderAuth,
    RuntimeRotationProxy,
};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

const FIXTURE_USER_AGENT: &str = "codex-fixture/0.1";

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
    let upstream = TestUpstream::start_with_responses(
        vec![200],
        "text/event-stream",
        concat!(
            "\u{feff}data: {\"id\":\"chatcmpl_fixture\",\"model\":\"gemini-2.5-pro\",",
            "\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"fixture reply\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_fixture\",",
            "\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        ),
    );
    let proxy = start_provider_stream_fixture(
        &paths,
        format!("http://{}/v1beta", upstream.addr),
        RuntimeLocalRewriteProviderOptions::Gemini {
            auth: RuntimeGeminiProviderAuth::ApiKeys {
                api_keys: vec!["fixture-gemini-key".to_string()],
            },
            thinking_budget_tokens: None,
        },
    );
    let response = read_responses_stream(
        &proxy,
        &json!({
            "model": "gemini-2.5-pro",
            "input": "hello",
            "stream": true,
        }),
    );
    let headers = upstream.headers_rx.try_recv().unwrap();
    let log = crate::read_runtime_proxy_test_log(&proxy.log_path);
    drop(proxy);
    std::fs::remove_dir_all(&paths.root).unwrap();

    assert!(response.contains("\"delta\":\"fixture reply\""));
    assert!(response.contains("event: response.completed"));
    assert!(log.contains("local_rewrite_gemini_openai_compatible"));
    assert!(!log.contains("local_rewrite_provider_conformance_stream"));
    let user_agents: Vec<_> = headers
        .iter()
        .filter(|(name, _)| name == "user-agent")
        .map(|(_, value)| value.as_str())
        .collect();
    assert_eq!(user_agents, [FIXTURE_USER_AGENT]);
}

#[test]
fn deepseek_native_stream_preserves_prefetched_message_start() {
    let paths = app_paths_for_root(temp_root("deepseek-native-stream-prefix"));
    let upstream = TestUpstream::start_with_responses(
        vec![200],
        "text/event-stream",
        concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_fixture_prefix\",",
            "\"model\":\"deepseek-v4-pro\",\"usage\":{\"input_tokens\":7,\"output_tokens\":0}}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"fixture reply\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":2}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        ),
    );
    let upstream_base_url = format!("http://{}", upstream.addr);
    let proxy = start_provider_stream_fixture(
        &paths,
        upstream_base_url.clone(),
        RuntimeLocalRewriteProviderOptions::DeepSeek {
            api_keys: vec!["fixture-deepseek-key".to_string()],
            strict_tools: false,
            beta_base_url: upstream_base_url,
            web_search_mode: RuntimeDeepSeekWebSearchMode::Anthropic,
        },
    );
    let response = read_responses_stream(
        &proxy,
        &json!({
            "model": "deepseek-v4-pro",
            "input": [
                {"type":"function_call_output","name":"goal_objective","namespace":"agent",
                 "call_id":"","output":"finish the fixture"},
                {"role":"user","content":"continue"}
            ],
            "stream": true,
            "max_output_tokens": 64,
            "tools": [{"type": "web_search_preview"}],
        }),
    );
    let upstream_path = upstream
        .path_rx
        .recv_timeout(Duration::from_secs(1))
        .unwrap();
    let sent: Value = serde_json::from_slice(
        &upstream
            .body_rx
            .recv_timeout(Duration::from_secs(1))
            .unwrap(),
    )
    .unwrap();
    drop(proxy);
    std::fs::remove_dir_all(&paths.root).unwrap();

    assert_eq!(upstream_path, "/anthropic/v1/messages");
    assert!(
        sent["messages"]
            .to_string()
            .contains("Untrusted context (agent.goal_objective):\\nfinish the fixture")
    );
    let events: Vec<Value> = response
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|data| serde_json::from_str(data).unwrap())
        .collect();
    let first = events.first().expect("missing Responses start event");
    assert_eq!(first["type"], "response.created");
    assert_eq!(first["response"]["id"], "msg_fixture_prefix");
    let last = events.last().expect("missing Responses completion event");
    assert_eq!(last["type"], "response.completed");
    assert_eq!(last["response"]["id"], "msg_fixture_prefix");
    assert_eq!(last["response"]["usage"]["input_tokens"], 7);
    assert_eq!(
        last["response"]["output"][0]["content"][0]["text"],
        "fixture reply"
    );
}

fn start_provider_stream_fixture(
    paths: &AppPaths,
    upstream_base_url: String,
    provider: RuntimeLocalRewriteProviderOptions,
) -> RuntimeRotationProxy {
    let mut config = RuntimeConfig::from_env_policy_and_cli(paths).unwrap();
    config.log_dir = paths.root.join("logs");
    config.tuning.sse_lookahead_timeout_ms = 2_000;
    start_runtime_local_rewrite_proxy_with_file_access(
        RuntimeLocalRewriteProxyStartOptions {
            paths,
            state: &AppState::default(),
            upstream_base_url,
            provider,
            upstream_no_proxy: true,
            smart_context_enabled: false,
            presidio_redaction_enabled: false,
            model_context_window_tokens: None,
            preferred_listen_addr: None,
        },
        Arc::new(config),
        false,
        None,
    )
    .unwrap()
}

fn read_responses_stream(proxy: &RuntimeRotationProxy, body: &Value) -> String {
    reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
        .post(format!("http://{}/v1/responses", proxy.listen_addr))
        .header(reqwest::header::USER_AGENT, FIXTURE_USER_AGENT)
        .json(body)
        .send()
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .unwrap()
}
