use crate::translator::{
    ProviderParamSupport, ProviderTransformInput, ProviderTransformResult, ProviderTranslator,
};
use crate::{ProviderEndpoint, ProviderId, ProviderWireFormat};

#[path = "deepseek/request_transform.rs"]
mod request_transform;
#[path = "deepseek/response.rs"]
mod response;
#[path = "deepseek/response_transform.rs"]
mod response_transform;
#[path = "deepseek/stream.rs"]
mod stream;
#[path = "deepseek/supported_params.rs"]
mod supported_params;
#[path = "deepseek/tooling.rs"]
mod tooling;
use self::response::deepseek_stream_event_from_chat_value;
pub use self::stream::{
    DEEPSEEK_PROVIDER_CORE_FIRST_EVENT_RETRY_LIMIT, DeepSeekProviderCoreStreamChatToolCall,
    DeepSeekProviderCoreStreamChoiceDelta, DeepSeekProviderCoreStreamChoiceMetadata,
    DeepSeekProviderCoreStreamChunkMetadata, DeepSeekProviderCoreStreamToolCallDelta,
    deepseek_provider_core_chat_stream_error, deepseek_provider_core_first_event_retry_allowed,
    deepseek_provider_core_function_call_arguments_delta_event,
    deepseek_provider_core_incremental_tool_argument_delta,
    deepseek_provider_core_output_item_added_event, deepseek_provider_core_output_item_done_event,
    deepseek_provider_core_output_text_delta_event,
    deepseek_provider_core_response_completed_event, deepseek_provider_core_response_created_event,
    deepseek_provider_core_stream_chat_assistant_message,
    deepseek_provider_core_stream_choice_delta, deepseek_provider_core_stream_choice_metadata,
    deepseek_provider_core_stream_chunk_metadata,
    deepseek_provider_core_stream_fallback_response_id,
    deepseek_provider_core_stream_fallback_tool_call_id,
    deepseek_provider_core_stream_first_choice,
    deepseek_provider_core_stream_function_call_arguments_delta_source,
    deepseek_provider_core_stream_output_text_item,
    deepseek_provider_core_stream_output_text_item_id,
    deepseek_provider_core_stream_response_id_from_chunk,
    deepseek_provider_core_stream_response_metadata, deepseek_provider_core_stream_response_value,
    deepseek_provider_core_stream_text_delta_source,
    deepseek_provider_core_stream_tool_call_added_item,
    deepseek_provider_core_stream_tool_call_delta, deepseek_provider_core_stream_tool_call_item,
    deepseek_provider_core_validate_stream_tool_call_arguments,
    deepseek_provider_core_validate_stream_tool_call_delta,
};
pub use self::tooling::{
    deepseek_rtk_wrapped_tool_arguments, deepseek_tool_call_thought_signature_object,
};

#[derive(Clone, Copy)]
pub struct DeepSeekTranslator;

pub(super) fn deepseek_kernel_body(input: prodex_kernel::rich::DeepSeekKernelInput<'_>) -> Vec<u8> {
    prodex_kernel::rich::deepseek_kernel(input)
        .unwrap_or_else(|error| panic!("kernel DeepSeek kernel failed: {error:?}"))
}

pub(super) fn deepseek_kernel_value(
    input: prodex_kernel::rich::DeepSeekKernelInput<'_>,
) -> serde_json::Value {
    let body = deepseek_kernel_body(input);
    serde_json::from_slice(&body)
        .unwrap_or_else(|error| panic!("kernel DeepSeek kernel returned invalid JSON: {error}"))
}

impl ProviderTranslator for DeepSeekTranslator {
    fn provider(&self) -> ProviderId {
        ProviderId::DeepSeek
    }

    fn client_wire_format(&self) -> ProviderWireFormat {
        ProviderWireFormat::OpenAiResponses
    }

    fn upstream_wire_format(&self) -> ProviderWireFormat {
        ProviderWireFormat::OpenAiChatCompletions
    }

    fn supported_params(&self, endpoint: ProviderEndpoint, _model: &str) -> ProviderParamSupport {
        supported_params::deepseek_supported_params(endpoint)
    }

    fn transform_request(&self, input: ProviderTransformInput) -> ProviderTransformResult {
        request_transform::deepseek_transform_request(self.provider(), input)
    }

    fn transform_response(&self, input: ProviderTransformInput) -> ProviderTransformResult {
        response_transform::deepseek_transform_response(self.provider(), input)
    }

    fn transform_stream_event(&self, input: ProviderTransformInput) -> ProviderTransformResult {
        stream::deepseek_transform_stream_event(self.provider(), input)
    }
}

fn deepseek_passthrough_endpoint(endpoint: ProviderEndpoint) -> bool {
    matches!(
        endpoint,
        ProviderEndpoint::ChatCompletions | ProviderEndpoint::Messages
    )
}

pub(super) fn deepseek_response_transform_gate(
    provider: ProviderId,
    input: &mut ProviderTransformInput,
) -> Option<crate::translator::ProviderTransformResult> {
    let endpoint = input.endpoint;
    if deepseek_passthrough_endpoint(endpoint) {
        return Some(crate::translator::ProviderTransformResult::lossless(
            provider,
            endpoint,
            ProviderWireFormat::OpenAiChatCompletions,
            ProviderWireFormat::OpenAiResponses,
            std::mem::take(&mut input.body),
        ));
    }
    (endpoint != ProviderEndpoint::Responses).then(|| {
        crate::translator::ProviderTransformResult::unsupported(
            provider,
            endpoint,
            ProviderWireFormat::OpenAiChatCompletions,
            ProviderWireFormat::OpenAiResponses,
            format!("DeepSeek translator does not support {}", endpoint.label()),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deepseek_provider_core_classifies_chat_stream_errors() {
        assert_eq!(
            deepseek_provider_core_chat_stream_error(&serde_json::json!({"error": "boom"})),
            Some(("provider_stream_error".to_string(), "boom".to_string()))
        );
        assert_eq!(
            deepseek_provider_core_chat_stream_error(&serde_json::json!({
                "error": {"code": 500, "detail": "bad"}
            })),
            Some(("500".to_string(), "bad".to_string()))
        );
        assert_eq!(
            deepseek_provider_core_chat_stream_error(&serde_json::json!({"error": {}})),
            Some((
                "provider_stream_error".to_string(),
                "Provider stream returned an embedded error".to_string(),
            ))
        );
        assert_eq!(
            deepseek_provider_core_chat_stream_error(&serde_json::json!({"ok": true})),
            None
        );
        let large_event = serde_json::json!({
            "error": {"type": "rate_limit", "message": "retry"},
            "unrelated": "x".repeat(4 * 1024 * 1024 + 1),
        });
        assert_eq!(
            deepseek_provider_core_chat_stream_error(&large_event),
            Some(("rate_limit".to_string(), "retry".to_string()))
        );
    }

    #[test]
    fn deepseek_provider_core_validates_stream_tool_call_arguments() {
        assert_eq!(
            deepseek_provider_core_validate_stream_tool_call_arguments(
                "DeepSeek",
                2,
                Some(""),
                "{}",
            ),
            Err("DeepSeek streamed a tool call without a function name at index 2".to_string())
        );
        assert_eq!(
            deepseek_provider_core_validate_stream_tool_call_arguments(
                "DeepSeek",
                3,
                Some("shell"),
                "",
            ),
            Ok(())
        );
        assert_eq!(
            deepseek_provider_core_validate_stream_tool_call_arguments(
                "DeepSeek",
                3,
                Some(" \u{2003}shell\u{3000}"),
                " 1 ",
            ),
            Ok(())
        );
        let error = deepseek_provider_core_validate_stream_tool_call_arguments(
            "DeepSeek",
            4,
            Some("shell"),
            "{bad",
        )
        .expect_err("malformed streamed arguments should be rejected");
        assert!(error.contains(
            "DeepSeek streamed malformed JSON arguments for tool call `shell` at index 4"
        ));
    }

    #[test]
    fn deepseek_stream_argument_validation_matches_serde_json_boundaries() {
        let mut cases = vec![
            (r#"{"value":"\uD800"}"#.to_string(), false),
            (r#"{"value":"\uDC00"}"#.to_string(), false),
            (r#"{"value":"\uD800\u0041"}"#.to_string(), false),
            (r#"{"value":"\uD83D\uDE00"}"#.to_string(), true),
            (r#"{"value":1e309}"#.to_string(), false),
            (r#"{"value":1e308}"#.to_string(), true),
            (r#"{"value":0.1e309}"#.to_string(), true),
            (r#"{"value":0.1e310}"#.to_string(), false),
            (r#"{"value":0e999999999999999999999999}"#.to_string(), true),
            (r#"{"value":1e-999999999999999999999999}"#.to_string(), true),
        ];
        cases.push((format!("{}0{}", "[".repeat(127), "]".repeat(127)), true));
        cases.push((format!("{}0{}", "[".repeat(128), "]".repeat(128)), false));
        cases.push((format!("{}0{}", "[".repeat(129), "]".repeat(129)), false));

        for (arguments, expected) in cases {
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&arguments).is_ok(),
                expected,
                "serde_json probe expectation changed for {arguments}"
            );
            assert_eq!(
                deepseek_provider_core_validate_stream_tool_call_arguments(
                    "DeepSeek",
                    5,
                    Some("shell"),
                    &arguments,
                )
                .is_ok(),
                expected,
                "kernel stream argument policy diverged for {arguments}"
            );
        }
    }

    #[test]
    fn deepseek_provider_core_validates_stream_tool_call_delta_shape() {
        assert_eq!(
            deepseek_provider_core_validate_stream_tool_call_delta(
                "DeepSeek",
                false,
                &serde_json::json!({"id": "call_1"})
            ),
            Err("DeepSeek streamed a tool call without a function object".to_string())
        );
        assert_eq!(
            deepseek_provider_core_validate_stream_tool_call_delta(
                "DeepSeek",
                true,
                &serde_json::json!({"id": "call_1"})
            ),
            Ok(())
        );
        assert_eq!(
            deepseek_provider_core_validate_stream_tool_call_delta(
                "DeepSeek",
                false,
                &serde_json::json!({"function": {"name": "shell"}})
            ),
            Ok(())
        );
    }

    #[test]
    fn deepseek_provider_core_extracts_stream_tool_call_delta_fields() {
        assert_eq!(
            deepseek_provider_core_stream_tool_call_delta(&serde_json::json!({
                "index": 7,
                "id": "call_7",
                "function": {
                    "name": "shell",
                    "arguments": "{\"cmd\":\"echo hi\"}",
                },
                "extra_content": {
                    "google": {
                        "thought_signature": "sig_7",
                    }
                }
            })),
            DeepSeekProviderCoreStreamToolCallDelta {
                index: 7,
                call_id: Some("call_7".to_string()),
                name: Some("shell".to_string()),
                argument_delta: Some("{\"cmd\":\"echo hi\"}".to_string()),
                thought_signature: Some("sig_7".to_string()),
            }
        );
        assert_eq!(
            deepseek_provider_core_stream_tool_call_delta(&serde_json::json!({
                "index": "bad",
                "function": {
                    "arguments": "",
                },
            })),
            DeepSeekProviderCoreStreamToolCallDelta::default()
        );
    }

    #[test]
    fn deepseek_provider_core_preserves_each_tool_argument_fragment() {
        assert_eq!(
            deepseek_provider_core_incremental_tool_argument_delta("", "{\"cmd\":"),
            Some("{\"cmd\":".to_string())
        );
        assert_eq!(
            deepseek_provider_core_incremental_tool_argument_delta("{\"cmd\":", "\"ls\"}"),
            Some("\"ls\"}".to_string())
        );
        assert_eq!(
            deepseek_provider_core_incremental_tool_argument_delta("{\"cmd\":", "{\"cmd\":"),
            Some("{\"cmd\":".to_string())
        );
        assert_eq!(
            deepseek_provider_core_incremental_tool_argument_delta("{\"cmd\":", "\\"),
            Some("\\".to_string())
        );
        assert_eq!(
            deepseek_provider_core_incremental_tool_argument_delta("", "é"),
            Some("é".to_string())
        );
        assert_eq!(
            deepseek_provider_core_incremental_tool_argument_delta("{\"cmd\":", ""),
            None
        );
    }

    #[test]
    fn deepseek_provider_core_first_event_retry_is_bounded_and_precommit_only() {
        assert!(deepseek_provider_core_first_event_retry_allowed(0, false));
        assert!(!deepseek_provider_core_first_event_retry_allowed(1, false));
        assert!(!deepseek_provider_core_first_event_retry_allowed(0, true));
    }

    #[test]
    fn deepseek_provider_core_shapes_stream_fallback_tool_call_id() {
        assert_eq!(
            deepseek_provider_core_stream_fallback_tool_call_id("deepseek", 7, 2),
            "call_deepseek_7_2"
        );
    }

    #[test]
    fn deepseek_provider_core_shapes_stream_output_text_item_id() {
        assert_eq!(
            deepseek_provider_core_stream_output_text_item_id("deepseek", 7),
            "msg_deepseek_7"
        );
    }

    #[test]
    fn deepseek_provider_core_shapes_stream_response_ids() {
        assert_eq!(
            deepseek_provider_core_stream_fallback_response_id("deepseek", 7),
            "resp_deepseek_7"
        );
        assert_eq!(
            deepseek_provider_core_stream_response_id_from_chunk(
                "deepseek",
                "resp_deepseek_7",
                &serde_json::json!({"id": "chatcmpl_1"}),
            ),
            Some("chatcmpl_1".to_string())
        );
        assert_eq!(
            deepseek_provider_core_stream_response_id_from_chunk(
                "deepseek",
                "chatcmpl_1",
                &serde_json::json!({"id": "chatcmpl_2"}),
            ),
            None
        );
        assert_eq!(
            deepseek_provider_core_stream_response_id_from_chunk(
                "deepseek",
                "resp_deepseek_7",
                &serde_json::json!({"choices": []}),
            ),
            None
        );
    }

    #[test]
    fn deepseek_provider_core_extracts_stream_chunk_metadata() {
        assert_eq!(
            deepseek_provider_core_stream_chunk_metadata(
                &serde_json::json!({
                    "model": "deepseek-v4-pro",
                    "created": 1782740700_u64,
                    "system_fingerprint": "fp_deepseek_stream",
                    "usage": {
                        "prompt_tokens": 11,
                        "completion_tokens": 5,
                        "total_tokens": 16,
                        "prompt_cache_hit_tokens": 3,
                        "prompt_cache_miss_tokens": 8,
                        "completion_tokens_details": {
                            "reasoning_tokens": 2,
                        }
                    },
                }),
                "deepseek",
            ),
            DeepSeekProviderCoreStreamChunkMetadata {
                model: Some("deepseek-v4-pro".to_string()),
                created_at: Some(1782740700),
                system_fingerprint: Some("fp_deepseek_stream".to_string()),
                usage: Some(serde_json::json!({
                    "input_tokens": 11,
                    "output_tokens": 5,
                    "total_tokens": 16,
                    "input_tokens_details": {
                        "cached_tokens": 3,
                    },
                    "output_tokens_details": {
                        "reasoning_tokens": 2,
                    },
                    "metadata": {
                        "deepseek": {
                            "prompt_cache_hit_tokens": 3,
                            "prompt_cache_miss_tokens": 8,
                        }
                    },
                })),
            }
        );
        assert_eq!(
            deepseek_provider_core_stream_chunk_metadata(
                &serde_json::json!({"system_fingerprint": ""}),
                "deepseek",
            ),
            DeepSeekProviderCoreStreamChunkMetadata::default()
        );
    }

    #[test]
    fn deepseek_provider_core_extracts_stream_choice_metadata() {
        let chunk = serde_json::json!({
            "choices": [{
                "delta": {},
                "finish_reason": "stop",
                "logprobs": {"content": [{"token": "done"}]},
            }]
        });
        let choice = deepseek_provider_core_stream_first_choice(&chunk)
            .expect("first streamed choice should be extracted");
        assert_eq!(
            deepseek_provider_core_stream_choice_metadata(choice),
            DeepSeekProviderCoreStreamChoiceMetadata {
                logprobs: Some(serde_json::json!({"content": [{"token": "done"}]})),
                finish_reason: Some("stop".to_string()),
            }
        );
        assert_eq!(
            deepseek_provider_core_stream_first_choice(&serde_json::json!({"choices": []})),
            None
        );
        assert_eq!(
            deepseek_provider_core_stream_choice_metadata(&serde_json::json!({"logprobs": null})),
            DeepSeekProviderCoreStreamChoiceMetadata::default()
        );
    }

    #[test]
    fn deepseek_provider_core_materializes_stream_choice_delta() {
        assert_eq!(
            deepseek_provider_core_stream_choice_delta(&serde_json::json!({
                "delta": {
                    "reasoning_content": "think",
                    "refusal": "no",
                    "annotations": [{"type": "url_citation"}],
                    "content": "done",
                    "tool_calls": [{
                        "index": 0,
                        "function": {"name": "shell"},
                    }],
                }
            })),
            DeepSeekProviderCoreStreamChoiceDelta {
                reasoning_content: Some("think".to_string()),
                refusal: Some("no".to_string()),
                annotations: vec![serde_json::json!({"type": "url_citation"})],
                content: Some("done".to_string()),
                tool_calls: vec![serde_json::json!({
                    "index": 0,
                    "function": {"name": "shell"},
                })],
            }
        );
        assert_eq!(
            deepseek_provider_core_stream_choice_delta(&serde_json::json!({})),
            DeepSeekProviderCoreStreamChoiceDelta::default()
        );
    }

    #[test]
    fn deepseek_provider_core_shapes_stream_response_metadata() {
        assert_eq!(
            deepseek_provider_core_stream_response_metadata(
                "deepseek",
                None,
                "",
                "",
                &[],
                None,
                None
            ),
            None
        );
        assert_eq!(
            deepseek_provider_core_stream_response_metadata(
                "deepseek",
                Some(serde_json::json!({"token": 0.7})),
                "thinking",
                "nope",
                &[serde_json::json!({"url": "https://example.test"})],
                Some("stop"),
                Some("fp_1"),
            ),
            Some(serde_json::json!({
                "deepseek": {
                    "logprobs": {"token": 0.7},
                    "reasoning_content": "thinking",
                    "refusal": "nope",
                    "annotations": [{"url": "https://example.test"}],
                    "finish_reason": "stop",
                    "system_fingerprint": "fp_1",
                }
            }))
        );
    }

    #[test]
    fn deepseek_provider_core_shapes_stream_response_value() {
        assert_eq!(
            deepseek_provider_core_stream_response_value("resp_1", vec![], None, None, None, None),
            serde_json::json!({
                "id": "resp_1",
                "output": [],
            })
        );
        assert_eq!(
            deepseek_provider_core_stream_response_value(
                "resp_2",
                vec![serde_json::json!({"type": "message"})],
                Some("deepseek-chat"),
                Some(serde_json::json!({"input_tokens": 1})),
                Some(serde_json::json!({"deepseek": {"finish_reason": "stop"}})),
                Some(serde_json::json!({"deepseek": {"request": "metadata"}, "app": {"id": 1}})),
            ),
            serde_json::json!({
                "id": "resp_2",
                "output": [{"type": "message"}],
                "model": "deepseek-chat",
                "usage": {"input_tokens": 1},
                "metadata": {
                    "deepseek": {
                        "finish_reason": "stop",
                        "request": "metadata",
                    },
                    "app": {"id": 1},
                },
            })
        );
    }

    #[test]
    fn deepseek_provider_core_shapes_stream_chat_assistant_message() {
        assert_eq!(
            deepseek_provider_core_stream_chat_assistant_message("", "", &[]),
            None
        );
        assert_eq!(
            deepseek_provider_core_stream_chat_assistant_message("done", "thought", &[]),
            Some(serde_json::json!({
                "role": "assistant",
                "content": "done",
                "reasoning_content": "thought",
            }))
        );
        assert_eq!(
            deepseek_provider_core_stream_chat_assistant_message(
                "",
                "",
                &[DeepSeekProviderCoreStreamChatToolCall {
                    call_id: "call_1".to_string(),
                    name: "tool".to_string(),
                    arguments: "{\"x\":1}".to_string(),
                    thought_signature: Some("sig_1".to_string()),
                }],
            ),
            Some(serde_json::json!({
                "role": "assistant",
                "content": "",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {
                        "name": "tool",
                        "arguments": "{\"x\":1}",
                    },
                    "extra_content": {
                        "google": {
                            "thought_signature": "sig_1",
                        }
                    }
                }],
            }))
        );
    }
}
