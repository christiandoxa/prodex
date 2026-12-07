use super::super::*;
use crate::{
    ProviderEndpoint, ProviderId, ProviderTransformLoss, ProviderTransformResult,
    ProviderWireFormat,
};

#[test]
fn deepseek_provider_core_simple_request_accepts_plain_text_first_turn() {
    let body = serde_json::to_vec(&serde_json::json!({
        "model": "deepseek-chat",
        "input": "hello",
        "stream": true,
        "temperature": 0.2
    }))
    .unwrap();
    assert!(deepseek_provider_core_simple_request(&body, |_| false));
}

#[test]
fn deepseek_provider_core_simple_request_rejects_bound_continuation_and_nonsimple_tools() {
    let continuation = serde_json::to_vec(&serde_json::json!({
        "model": "deepseek-chat",
        "input": "hello",
        "previous_response_id": "resp_1"
    }))
    .unwrap();
    assert!(deepseek_provider_core_simple_request(&continuation, |_| {
        false
    }));
    assert!(!deepseek_provider_core_simple_request(
        &continuation,
        |id| id == "resp_1"
    ));

    let tools = serde_json::to_vec(&serde_json::json!({
        "model": "deepseek-chat",
        "input": "hello",
        "tools": [{"type":"web_search_preview"}]
    }))
    .unwrap();
    assert!(!deepseek_provider_core_simple_request(&tools, |_| false));
}

#[test]
fn deepseek_provider_core_request_body_allows_only_retryable_losses() {
    let result = ProviderTransformResult {
        provider: ProviderId::DeepSeek,
        endpoint: ProviderEndpoint::Responses,
        from_format: ProviderWireFormat::OpenAiResponses,
        to_format: ProviderWireFormat::OpenAiChatCompletions,
        body: Some(br#"{"model":"deepseek-chat"}"#.to_vec()),
        headers: Default::default(),
        metadata: Default::default(),
        loss: ProviderTransformLoss::Lossless,
    };
    assert_eq!(
        deepseek_provider_core_request_body(&result),
        Some(br#"{"model":"deepseek-chat"}"#.to_vec())
    );
}

#[test]
fn deepseek_provider_core_messages_from_responses_request_replays_history_and_input() {
    let value = serde_json::json!({
        "input": "hello",
        "instructions": "Please be concise."
    });
    let history = vec![serde_json::json!({"role":"user","content":"read docs"})];
    let messages =
        deepseek_provider_core_messages_from_responses_request(&value, &history, false, "deepseek")
            .unwrap()
            .unwrap();

    assert_eq!(messages[0]["role"], "system");
    assert_eq!(messages[0]["content"], "Please be concise.");
    assert_eq!(messages[1]["role"], "user");
    assert_eq!(messages[1]["content"], "read docs");
    assert_eq!(messages[2]["role"], "user");
    assert_eq!(messages[2]["content"], "hello");
}

#[test]
fn deepseek_provider_core_messages_from_responses_request_rejects_bad_input_items() {
    let value = serde_json::json!({
        "input": [{"role": "user", "content": "hi"}, 42]
    });
    assert!(
        deepseek_provider_core_messages_from_responses_request(&value, &[], false, "deepseek")
            .is_err()
    );
}

#[test]
fn deepseek_provider_core_json_string_helpers_preserve_runtime_shape() {
    let value = serde_json::json!({
        "name": "top",
        "function": {"name": "nested"},
        "other": 1
    });
    let object = value.as_object().unwrap();

    assert_eq!(
        deepseek_provider_core_json_string(object, &["missing", "name"]),
        Some("top".to_string())
    );
    assert_eq!(
        deepseek_provider_core_json_string_at_path(object, &["function", "name"]),
        Some("nested".to_string())
    );
    assert_eq!(
        deepseek_provider_core_json_string_at_path(object, &[]),
        None
    );
}

#[test]
fn deepseek_provider_core_maps_primitive_request_fields() {
    let value = serde_json::json!({
        "temperature": 0.2,
        "top_p": 0.9,
        "max_output_tokens": 123,
        "logprobs": true,
        "top_logprobs": 3,
        "stop": ["a", "b"],
        "user_id": " user_1 "
    });
    let mut request = serde_json::Map::new();

    deepseek_provider_core_insert_primitive_request_fields(&value, &mut request, "DeepSeek")
        .unwrap();

    assert_eq!(request["temperature"], 0.2);
    assert_eq!(request["top_p"], 0.9);
    assert_eq!(request["max_tokens"], 123);
    assert_eq!(request["logprobs"], true);
    assert_eq!(
        deepseek_provider_core_top_logprobs_from_responses_request(&value, "DeepSeek").unwrap(),
        Some(serde_json::json!(3))
    );
    assert_eq!(
        deepseek_provider_core_stop_from_responses_request(&value, "DeepSeek").unwrap(),
        Some(serde_json::json!(["a", "b"]))
    );
    assert_eq!(
        deepseek_provider_core_user_id_from_responses_request(&value, "DeepSeek").unwrap(),
        Some("user_1".to_string())
    );
}

#[test]
fn deepseek_provider_core_rejects_invalid_primitive_request_fields() {
    assert!(
        deepseek_provider_core_stop_from_responses_request(
            &serde_json::json!({"stop": [1]}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek stop sequences must be strings")
    );
    assert!(
        deepseek_provider_core_insert_primitive_request_fields(
            &serde_json::json!({"max_tokens": 0}),
            &mut serde_json::Map::new(),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek max_tokens must be a positive integer")
    );
    assert!(
        deepseek_provider_core_top_logprobs_from_responses_request(
            &serde_json::json!({"top_logprobs": 1}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek top_logprobs requires logprobs=true")
    );
    assert!(
        deepseek_provider_core_user_id_from_responses_request(
            &serde_json::json!({"user": "bad!"}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek user_id must use only letters")
    );
}

#[test]
fn deepseek_provider_core_rejects_unsupported_request_fields() {
    assert!(
        deepseek_provider_core_reject_unsupported_request_fields(
            &serde_json::json!({"frequency_penalty": 1}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek frequency_penalty is deprecated")
    );
    assert!(
        deepseek_provider_core_reject_unsupported_request_fields(
            &serde_json::json!({"stream_options": {"include_usage": true}}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek stream_options requires stream=true")
    );
    assert!(
        deepseek_provider_core_reject_unsupported_request_fields(
            &serde_json::json!({"modalities": ["text", "audio"]}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek Responses adapter only supports text modality")
    );
    deepseek_provider_core_reject_unsupported_request_fields(
        &serde_json::json!({
            "stream": true,
            "stream_options": {"include_usage": true},
            "parallel_tool_calls": true,
            "modalities": ["text"],
            "truncation": "disabled",
            "store": false,
            "background": false,
            "include": []
        }),
        "DeepSeek",
    )
    .unwrap();
}

#[test]
fn deepseek_provider_core_rejects_beta_completion_fields() {
    assert!(
        deepseek_provider_core_reject_beta_completion_fields(
            &serde_json::json!({"prefix": "a"}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek chat prefix completion requires the beta chat endpoint")
    );
    assert!(
        deepseek_provider_core_reject_beta_completion_fields(
            &serde_json::json!({"suffix": "b"}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek FIM suffix completion requires the beta /completions endpoint")
    );
    assert!(
        deepseek_provider_core_reject_beta_completion_fields(
            &serde_json::json!({"prompt": "c"}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek prompt completions require the beta /completions endpoint")
    );
}

#[test]
fn deepseek_provider_core_maps_response_format_and_metadata() {
    let value = serde_json::json!({
        "response_format": {"type": "json_schema"},
        "metadata": {"tag": "one"},
        "client_metadata": {"client": true},
        "prompt_cache_key": " cache-key ",
        "prompt_cache_retention": "24h"
    });

    assert_eq!(
        deepseek_provider_core_response_format_from_responses_request(&value, "DeepSeek").unwrap(),
        Some(serde_json::json!({"type": "json_object"}))
    );

    let metadata = deepseek_provider_core_response_metadata_from_responses_request(
        &value, "DeepSeek", "deepseek",
    )
    .unwrap()
    .unwrap();

    assert_eq!(metadata["tag"], "one");
    assert_eq!(metadata["client_metadata"]["client"], true);
    assert_eq!(metadata["prompt_cache_key"], " cache-key ");
    assert_eq!(metadata["prompt_cache_retention"], "24h");
    assert_eq!(
        metadata["deepseek"]["degraded_response_format"]["from"],
        "json_schema"
    );
}

#[test]
fn deepseek_provider_core_rejects_invalid_response_format_and_metadata() {
    assert!(
        deepseek_provider_core_response_format_from_responses_request(
            &serde_json::json!({"response_format": {"type": "xml"}}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek response_format type `xml` is not supported")
    );
    assert!(
        deepseek_provider_core_response_metadata_from_responses_request(
            &serde_json::json!({"metadata": []}),
            "DeepSeek",
            "deepseek",
        )
        .unwrap_err()
        .contains("DeepSeek request metadata must be an object")
    );
    assert!(
        deepseek_provider_core_response_metadata_from_responses_request(
            &serde_json::json!({"metadata": {"deepseek": true}}),
            "DeepSeek",
            "deepseek",
        )
        .unwrap_err()
        .contains("DeepSeek request metadata.deepseek must be an object")
    );
}

#[test]
fn deepseek_provider_core_notes_thinking_tool_choice_omission() {
    let mut metadata = None;

    deepseek_provider_core_note_thinking_tool_choice_omission(
        &serde_json::json!({"tool_choice": "required"}),
        true,
        "DeepSeek",
        "deepseek",
        &mut metadata,
    );

    let metadata = metadata.unwrap();
    assert_eq!(
        metadata["deepseek"]["omitted_tool_choice"]["from"],
        "required"
    );
    assert!(
        metadata["deepseek"]["omitted_tool_choice"]["reason"]
            .as_str()
            .unwrap()
            .contains("DeepSeek thinking mode")
    );
}

#[test]
fn deepseek_provider_core_ensures_json_prompt_instruction() {
    let mut messages = vec![serde_json::json!({
        "role": "user",
        "content": "hello"
    })];

    deepseek_provider_core_ensure_json_prompt_instruction(&mut messages);

    assert_eq!(messages[0]["role"], "system");
    assert_eq!(messages[0]["content"], "Respond with valid JSON only.");
    assert_eq!(messages.len(), 2);

    deepseek_provider_core_ensure_json_prompt_instruction(&mut messages);
    assert_eq!(messages.len(), 2);
}
