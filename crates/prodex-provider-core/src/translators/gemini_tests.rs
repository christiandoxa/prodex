use super::*;
use serde_json::json;

#[test]
fn gemini_supported_parameter_report_comes_from_kernel() {
    let kernel_report = prodex_kernel::rich::openai_compat_supported_params("Gemini")
        .expect("kernel Gemini supported-parameter report");
    let report = GeminiTranslator.supported_params(ProviderEndpoint::Responses, "gemini-2.5-pro");
    assert!(report.supported);
    assert_eq!(kernel_report.len(), report.unsupported.len());
    assert_eq!(
        report
            .unsupported
            .iter()
            .map(|parameter| (parameter.field.as_str(), parameter.reason.as_str()))
            .collect::<Vec<_>>(),
        vec![(
            "response_format.type",
            "Gemini v1 translator supports only text, json_object, and json_schema response formats",
        ),]
    );
}

#[test]
fn gemini_response_and_stream_transforms_share_endpoint_gates() {
    let translator = GeminiTranslator;
    let body = b"native payload";

    for endpoint in [
        ProviderEndpoint::ChatCompletions,
        ProviderEndpoint::Messages,
        ProviderEndpoint::Embeddings,
    ] {
        for result in [
            translator.transform_response(ProviderTransformInput::new(endpoint, body)),
            translator.transform_stream_event(ProviderTransformInput::new(endpoint, body)),
        ] {
            assert_eq!(
                result.loss,
                crate::translator::ProviderTransformLoss::Lossless
            );
            assert_eq!(result.body.as_deref(), Some(body.as_slice()));
        }
    }

    for result in [
        translator.transform_response(ProviderTransformInput::new(
            ProviderEndpoint::ResponsesCompact,
            body,
        )),
        translator.transform_stream_event(ProviderTransformInput::new(
            ProviderEndpoint::ResponsesCompact,
            body,
        )),
    ] {
        assert_eq!(
            result.loss,
            crate::translator::ProviderTransformLoss::UnsupportedUpstream {
                reason: "Gemini translator does not support responses/compact".into(),
            }
        );
        assert!(result.body.is_none());
    }
}

#[test]
fn gemini_provider_core_kernel_kernel_preserves_escaped_values() {
    let response_id = "resp_\"🔥\n";
    assert_eq!(
        gemini_provider_core_response_created_event(1, 2, response_id)["response"]["id"],
        response_id
    );

    let usage = super::gemini_responses_usage(&json!({
        "promptTokenCount": 3,
        "candidatesTokenCount": 5,
        "totalTokenCount": 0,
    }))
    .unwrap();
    assert_eq!(usage["total_tokens"], 0);
}

#[test]
fn gemini_provider_core_shapes_response_stream_events() {
    let response = json!({"id": "resp_1"});
    let item = json!({"type": "message"});
    let metadata = json!({"gemini": {"finishReason": "STOP"}});

    assert_eq!(
        gemini_provider_core_response_created_event(1, 123, "resp_1"),
        json!({
            "type": "response.created",
            "sequence_number": 1,
            "created_at": 123,
            "response": {"id": "resp_1"},
        })
    );
    assert_eq!(
        gemini_provider_core_response_completed_event(2, 123, &response),
        json!({
            "type": "response.completed",
            "sequence_number": 2,
            "created_at": 123,
            "response": response,
        })
    );
    assert_eq!(
        gemini_provider_core_response_incomplete_event(
            3,
            123,
            "resp_1",
            "max_output_tokens",
            "truncated"
        ),
        json!({
            "type": "response.incomplete",
            "sequence_number": 3,
            "created_at": 123,
            "response": {
                "id": "resp_1",
                "status": "incomplete",
                "incomplete_details": {
                    "reason": "max_output_tokens",
                    "message": "truncated",
                },
            },
        })
    );
    assert_eq!(
        gemini_provider_core_response_metadata_event(4, 123, "resp_1", metadata.clone()),
        json!({
            "type": "response.metadata",
            "sequence_number": 4,
            "created_at": 123,
            "response_id": "resp_1",
            "metadata": metadata,
        })
    );
    assert_eq!(
        gemini_provider_core_output_item_added_event(5, &item),
        json!({
            "type": "response.output_item.added",
            "sequence_number": 5,
            "item": item,
        })
    );
    assert_eq!(
        gemini_provider_core_output_item_done_event(6, Some("resp_1"), &item),
        json!({
            "type": "response.output_item.done",
            "sequence_number": 6,
            "response_id": "resp_1",
            "item": item,
        })
    );
    assert_eq!(
        gemini_provider_core_output_item_done_event(7, None, &json!({"type": "web_search_call"})),
        json!({
            "type": "response.output_item.done",
            "sequence_number": 7,
            "item": {"type": "web_search_call"},
        })
    );
    assert_eq!(
        gemini_provider_core_output_text_delta_event(8, 123, "resp_1", "hello"),
        json!({
            "type": "response.output_text.delta",
            "sequence_number": 8,
            "created_at": 123,
            "response_id": "resp_1",
            "delta": "hello",
        })
    );
    assert_eq!(
        gemini_provider_core_reasoning_summary_part_added_event(8, "resp_1", 0),
        json!({
            "type": "response.reasoning_summary_part.added",
            "sequence_number": 8,
            "response_id": "resp_1",
            "summary_index": 0,
        })
    );
    assert_eq!(
        gemini_provider_core_reasoning_summary_text_delta_event(9, "resp_1", 0, "thinking"),
        json!({
            "type": "response.reasoning_summary_text.delta",
            "sequence_number": 9,
            "response_id": "resp_1",
            "summary_index": 0,
            "delta": "thinking",
        })
    );
    assert_eq!(
        gemini_provider_core_stream_output_message_item(vec![
            gemini_provider_core_stream_output_text_content("visible")
        ]),
        json!({
            "type": "message",
            "role": "assistant",
            "content": [{"type": "output_text", "text": "visible"}],
        })
    );
}

#[test]
fn gemini_provider_core_shapes_stream_delta_sources() {
    assert_eq!(
        gemini_provider_core_stream_output_text_item_id(9),
        "msg_gemini_00000000-0000-0009-8000-000004800001"
    );
    assert_eq!(
        gemini_provider_core_stream_media_item_id(9),
        "msg_gemini_media_00000000-0000-0009-8000-000004800002"
    );
    assert_eq!(
        gemini_provider_core_stream_citation_item_id(9),
        "msg_gemini_citations_00000000-0000-0009-8000-000004800003"
    );
    assert_eq!(
        gemini_provider_core_stream_fallback_response_id(9),
        "resp_gemini_9"
    );
    assert_eq!(
        gemini_provider_core_stream_fallback_tool_call_id(9, 2),
        "call_gemini_9_2"
    );
    assert_eq!(
        gemini_provider_core_stream_text_delta_source("hello"),
        json!({
            "candidates": [{
                "content": {
                    "parts": [{"text": "hello"}]
                }
            }]
        })
    );
    assert_eq!(
        gemini_provider_core_stream_reasoning_delta_source("thinking"),
        json!({
            "candidates": [{
                "content": {
                    "parts": [{"text": "thinking", "thought": true}]
                }
            }]
        })
    );
}

#[test]
fn gemini_provider_core_shapes_stream_tool_calls() {
    let parsed = gemini_provider_core_stream_function_call_delta(&json!({
        "id": "call_1",
        "name": "shell",
        "args": {"cmd": "pwd"},
    }));
    assert_eq!(parsed.explicit_call_id.as_deref(), Some("call_1"));
    assert_eq!(parsed.name, "shell");
    assert_eq!(parsed.arguments, "{\"cmd\":\"pwd\"}");

    let defaults = gemini_provider_core_stream_function_call_delta(&json!({"id": "  "}));
    assert_eq!(defaults.explicit_call_id, None);
    assert_eq!(defaults.name, "tool_call");
    assert_eq!(defaults.arguments, "{}");

    let typed = gemini_provider_core_stream_function_call_delta(&json!({
        "id": 7,
        "name": false,
        "args": "raw",
    }));
    assert_eq!(typed.explicit_call_id, None);
    assert_eq!(typed.name, "tool_call");
    assert_eq!(typed.arguments, "\"raw\"");

    let fallback = gemini_provider_core_stream_tool_call(9, 2, None, None, "not-json", Some("sig"));
    assert_eq!(fallback.call_id, "call_gemini_9_2");
    assert_eq!(fallback.name, "tool_call");
    assert_eq!(fallback.arguments, "not-json");
    assert_eq!(fallback.thought_signature.as_deref(), Some("sig"));

    let explicit =
        gemini_provider_core_stream_tool_call(9, 3, Some("call_1"), Some("shell"), "{}", None);
    assert_eq!(explicit.call_id, "call_1");
    assert_eq!(explicit.name, "shell");
    assert_eq!(
        gemini_provider_core_stream_tool_call(9, 4, Some(""), Some(""), "{}", None),
        GeminiProviderCoreStreamToolCall {
            call_id: String::new(),
            name: String::new(),
            arguments: "{}".to_string(),
            thought_signature: None,
        }
    );
    assert_eq!(
        gemini_provider_core_stream_tool_call_ids(&[
            fallback.clone(),
            GeminiProviderCoreStreamToolCall {
                call_id: " ".to_string(),
                name: "empty".to_string(),
                arguments: String::new(),
                thought_signature: None,
            },
            explicit.clone(),
        ]),
        vec!["call_gemini_9_2".to_string(), "call_1".to_string()]
    );
}

#[test]
fn gemini_provider_core_shapes_stream_function_call_arguments_delta() {
    assert!(gemini_provider_core_stream_should_emit_function_call_arguments_delta("shell"));
    assert!(!gemini_provider_core_stream_should_emit_function_call_arguments_delta("tool_search"));
    assert!(!gemini_provider_core_stream_should_emit_function_call_arguments_delta("apply_patch"));
    assert_eq!(
        gemini_provider_core_stream_function_call_arguments_delta_source(
            "call_1",
            "shell",
            "{\"cmd\":\"pwd\"}",
        ),
        json!({
            "candidates": [{
                "content": {
                    "parts": [{
                        "functionCall": {
                            "id": "call_1",
                            "name": "shell",
                            "args": {"cmd": "pwd"},
                        }
                    }]
                }
            }]
        })
    );
    assert_eq!(
        gemini_provider_core_stream_function_call_arguments_delta_source(
            "call_raw", "raw_tool", "not-json",
        )["candidates"][0]["content"]["parts"][0]["functionCall"]["args"],
        json!({})
    );
    assert_eq!(
        gemini_provider_core_function_call_arguments_delta_event(8, "call_1", "{\"x\":1}"),
        json!({
            "type": "response.function_call_arguments.delta",
            "sequence_number": 8,
            "call_id": "call_1",
            "delta": "{\"x\":1}",
        })
    );
    assert_eq!(
        gemini_provider_core_function_call_arguments_delta_event_with_thought_signature(
            gemini_provider_core_function_call_arguments_delta_event(8, "call_1", "{\"x\":1}"),
            Some("sig_delta"),
        ),
        json!({
            "type": "response.function_call_arguments.delta",
            "sequence_number": 8,
            "call_id": "call_1",
            "delta": "{\"x\":1}",
            "thought_signature": "sig_delta",
        })
    );
    assert_eq!(
        gemini_provider_core_function_call_arguments_delta_event_with_thought_signature(
            json!({
                "type": "response.function_call_arguments.delta",
                "call_id": "call_1",
                "delta": "{\"x\":1}",
            }),
            Some("sig_delta"),
        ),
        json!({
            "type": "response.function_call_arguments.delta",
            "call_id": "call_1",
            "delta": "{\"x\":1}",
            "thought_signature": "sig_delta",
        })
    );
    assert_eq!(
        gemini_provider_core_function_call_arguments_delta_event_with_thought_signature(
            json!({
                "type": "response.function_call_arguments.delta",
                "sequence_number": "invalid",
                "call_id": "call_1",
                "delta": "{\"x\":1}",
                "extra": true,
            }),
            Some("sig_fallback"),
        ),
        json!({
            "type": "response.function_call_arguments.delta",
            "sequence_number": "invalid",
            "call_id": "call_1",
            "delta": "{\"x\":1}",
            "extra": true,
            "thought_signature": "sig_fallback",
        })
    );
    let unchanged = json!({
        "type": "response.function_call_arguments.delta",
        "sequence_number": 9,
        "call_id": "call_2",
        "delta": "{}",
    });
    assert_eq!(
        gemini_provider_core_function_call_arguments_delta_event_with_thought_signature(
            unchanged.clone(),
            None,
        ),
        unchanged,
    );
}

#[path = "gemini_tool_call_tests.rs"]
mod tool_call_expected;

#[test]
fn gemini_provider_core_shapes_stream_message_items() {
    assert_eq!(
        gemini_provider_core_stream_output_text_content("citation"),
        json!({"type": "output_text", "text": "citation"})
    );
    assert_eq!(
        gemini_provider_core_stream_message_item(
            "msg_1",
            vec![gemini_provider_core_stream_output_text_content("citation")],
        ),
        json!({
            "id": "msg_1",
            "type": "message",
            "role": "assistant",
            "content": [{"type": "output_text", "text": "citation"}],
        })
    );
}

#[test]
fn gemini_provider_core_shapes_stream_chat_assistant_message() {
    assert_eq!(
        gemini_provider_core_stream_chat_assistant_message(
            "",
            "",
            &[],
            &[json!({"videoMetadata": {}})],
            &[],
            Some(&json!({"gemini": "metadata-only"})),
            &[],
        ),
        None
    );

    let message = gemini_provider_core_stream_chat_assistant_message(
        "visible",
        "thinking",
        &[json!({"type": "input_image"})],
        &[json!({"videoMetadata": {}})],
        &[json!({"type": "image_generation_call"})],
        Some(&json!({"gemini": {"finishReason": "STOP"}})),
        &[GeminiProviderCoreStreamToolCall {
            call_id: "call_1".to_string(),
            name: "shell".to_string(),
            arguments: "{\"cmd\":\"pwd\"}".to_string(),
            thought_signature: Some("sig".to_string()),
        }],
    )
    .unwrap();

    assert_eq!(message["role"], "assistant");
    assert_eq!(message["content"], "visible");
    assert_eq!(message["reasoning_content"], "thinking");
    assert_eq!(message["gemini_media_content"][0]["type"], "input_image");
    assert_eq!(
        message["gemini_native_parts"][0]["videoMetadata"],
        json!({})
    );
    assert_eq!(
        message["gemini_image_generation"][0]["type"],
        "image_generation_call"
    );
    assert_eq!(message["gemini_metadata"]["gemini"]["finishReason"], "STOP");
    assert_eq!(message["tool_calls"][0]["id"], "call_1");
    assert_eq!(message["tool_calls"][0]["function"]["name"], "shell");
    assert_eq!(message["tool_calls"][0]["gemini_thought_signature"], "sig");

    assert_eq!(
        gemini_provider_core_stream_chat_assistant_message(
            "",
            "",
            &[],
            &[],
            &[],
            None,
            &[GeminiProviderCoreStreamToolCall {
                call_id: "call_2".to_string(),
                name: "tool_call".to_string(),
                arguments: String::new(),
                thought_signature: None,
            }],
        )
        .unwrap()["content"],
        ""
    );
}

#[test]
fn gemini_provider_core_shapes_stream_output_items() {
    let output = gemini_provider_core_stream_output_items(
        Some(&json!({"type": "web_search_call"})),
        &[json!({"type": "image_generation_call"})],
        "visible",
        &[json!({"type": "input_image"})],
        Some("citation"),
        &[
            GeminiProviderCoreStreamToolCall {
                call_id: "call_1".to_string(),
                name: "plain_tool".to_string(),
                arguments: "{\"path\":\"README.md\"}".to_string(),
                thought_signature: Some("sig".to_string()),
            },
            GeminiProviderCoreStreamToolCall {
                call_id: "call_2".to_string(),
                name: "raw_tool".to_string(),
                arguments: "not-json".to_string(),
                thought_signature: None,
            },
            GeminiProviderCoreStreamToolCall {
                call_id: "call_3".to_string(),
                name: "blocked_tool".to_string(),
                arguments: "{\"cmd\":\"rm -rf /\"}".to_string(),
                thought_signature: None,
            },
        ],
        |name, _args| (name == "blocked_tool").then(|| "blocked by policy".to_string()),
    );

    assert_eq!(output[0]["type"], "web_search_call");
    assert_eq!(output[1]["type"], "image_generation_call");
    assert_eq!(output[2]["content"][0]["text"], "visible");
    assert_eq!(output[2]["content"][1]["type"], "input_image");
    assert_eq!(output[3]["content"][0]["text"], "citation");
    assert_eq!(output[4]["type"], "function_call");
    assert_eq!(output[4]["call_id"], "call_1");
    assert_eq!(output[4]["name"], "plain_tool");
    assert_eq!(output[4]["arguments"], "{\"path\":\"README.md\"}");
    assert_eq!(output[4]["gemini_thought_signature"], "sig");
    assert_eq!(output[5]["call_id"], "call_2");
    assert_eq!(output[5]["arguments"], "not-json");
    assert_eq!(output[6]["content"][0]["text"], "blocked by policy");

    let empty_citation =
        gemini_provider_core_stream_output_items(None, &[], "", &[], Some(""), &[], |_, _| None);
    assert_eq!(empty_citation[0]["content"][0]["text"], "");
}

#[test]
fn gemini_provider_core_shapes_stream_response_value() {
    assert_eq!(
        gemini_provider_core_stream_response_id_from_chunk(
            "resp_gemini_9",
            &json!({"responseId": "resp_real"})
        ),
        Some("resp_real".to_string())
    );
    assert_eq!(
        gemini_provider_core_stream_response_id_from_chunk(
            "resp_real",
            &json!({"responseId": "resp_new"})
        ),
        None
    );
    assert_eq!(
        gemini_provider_core_stream_response_id_from_chunk(
            "resp_gemini_9",
            &json!({"responseId": 7, "id": "resp_fallback"})
        ),
        None
    );
    assert_eq!(
        gemini_provider_core_stream_response_id_from_chunk(
            "resp_gemini_9",
            &json!({"id": "resp_fallback"})
        ),
        Some("resp_fallback".to_string())
    );
    assert_eq!(
        gemini_provider_core_stream_response_value(
            "resp_1",
            vec![json!({"type": "message"})],
            Some("gemini-test"),
            Some(json!({"input_tokens": 1, "output_tokens": 2})),
            Some(json!({"gemini": {"finishReason": "STOP"}})),
        ),
        json!({
            "id": "resp_1",
            "output": [{"type": "message"}],
            "model": "gemini-test",
            "usage": {"input_tokens": 1, "output_tokens": 2},
            "metadata": {"gemini": {"finishReason": "STOP"}},
        })
    );
    assert_eq!(
        gemini_provider_core_stream_response_value("resp_empty", Vec::new(), None, None, None),
        json!({"id": "resp_empty", "output": []})
    );
}

#[test]
fn gemini_provider_core_extracts_stream_chunk_metadata() {
    let metadata = gemini_provider_core_stream_chunk_metadata(
        "resp_gemini_9",
        &json!({
            "responseId": "resp_real",
            "modelVersion": "gemini-test",
            "usageMetadata": {
                "promptTokenCount": 3,
                "candidatesTokenCount": 5,
                "totalTokenCount": 8,
                "thoughtsTokenCount": 2
            },
            "candidates": [{
                "finishReason": "STOP",
                "avgLogprobs": -0.5,
                "content": {"parts": [{"text": "hi"}]}
            }]
        }),
    );

    assert_eq!(metadata.response_id.as_deref(), Some("resp_real"));
    assert_eq!(metadata.model.as_deref(), Some("gemini-test"));
    assert_eq!(metadata.finish_reason.as_deref(), Some("STOP"));
    assert_eq!(metadata.usage.as_ref().unwrap()["input_tokens"], json!(3));
    assert_eq!(
        metadata.usage.as_ref().unwrap()["output_tokens_details"]["reasoning_tokens"],
        json!(2)
    );
    assert_eq!(
        metadata.response_metadata.as_ref().unwrap()["gemini"]["avgLogprobs"],
        json!(-0.5)
    );

    assert_eq!(
        gemini_provider_core_stream_chunk_metadata("resp_real", &json!({"responseId": "new"}))
            .response_id,
        None
    );
}

#[test]
fn gemini_provider_core_extracts_stream_candidate_parts() {
    let value = json!({
        "candidates": [{
            "content": {
                "parts": [
                    {"text": "thinking", "thought": true},
                    {"text": "visible"},
                    {"functionCall": {"name": "shell"}},
                    {"videoMetadata": {"fps": 24}}
                ]
            }
        }]
    });
    let parts = gemini_provider_core_stream_candidate_parts(&value).unwrap();

    assert_eq!(parts.len(), 4);
    assert_eq!(
        gemini_provider_core_stream_part_text(&parts[0]),
        Some("thinking")
    );
    assert!(gemini_provider_core_stream_part_is_thought(&parts[0]));
    assert_eq!(
        gemini_provider_core_stream_part_text(&json!({"text": ""})),
        None
    );
    assert_eq!(
        gemini_provider_core_stream_part_function_call(&parts[2])
            .and_then(|function_call| function_call.get("name"))
            .and_then(serde_json::Value::as_str),
        Some("shell")
    );
    assert!(gemini_provider_core_stream_part_has_video_metadata(
        &parts[3]
    ));
    assert!(gemini_provider_core_stream_candidate_parts(&json!({})).is_none());
}

fn transformed_gemini_sse_value(body: &[u8]) -> (&str, serde_json::Value) {
    let body = std::str::from_utf8(body).expect("transformed Gemini SSE is UTF-8");
    let mut lines = body.lines();
    let event = lines
        .next()
        .and_then(|line| line.strip_prefix("event: "))
        .expect("transformed Gemini SSE has event line");
    let data = lines
        .next()
        .and_then(|line| line.strip_prefix("data: "))
        .expect("transformed Gemini SSE has data line");
    (
        event,
        serde_json::from_str(data).expect("transformed Gemini SSE data is JSON"),
    )
}

#[test]
fn gemini_provider_core_transforms_raw_stream_events() {
    let translator = GeminiTranslator;

    let text = translator.transform_stream_event(ProviderTransformInput::new(
        ProviderEndpoint::Responses,
        br#"data: {"candidates":[{"content":{"parts":[{"text":"hello"}]}}]}

"#,
    ));
    let text_body = text.body.as_deref().expect("text stream transform body");
    let (event, value) = transformed_gemini_sse_value(text_body);
    assert_eq!(event, "response.output_text.delta");
    assert_eq!(value["type"], "response.output_text.delta");
    assert_eq!(value["delta"], "hello");

    let reasoning = translator.transform_stream_event(ProviderTransformInput::new(
        ProviderEndpoint::Responses,
        br#"data: {"candidates":[{"content":{"parts":[{"text":"think","thought":true}]}}]}

"#,
    ));
    let reasoning_body = reasoning
        .body
        .as_deref()
        .expect("reasoning stream transform body");
    let (event, value) = transformed_gemini_sse_value(reasoning_body);
    assert_eq!(event, "response.reasoning_summary_text.delta");
    assert_eq!(value["delta"], "think");

    let tool = translator.transform_stream_event(ProviderTransformInput::new(
        ProviderEndpoint::Responses,
        br#"data: {"candidates":[{"content":{"parts":[{"functionCall":{"id":"call_1","name":"shell","args":{"cmd":"pwd"}}}]}}]}

"#,
    ));
    let tool_body = tool.body.as_deref().expect("tool stream transform body");
    let (event, value) = transformed_gemini_sse_value(tool_body);
    assert_eq!(event, "response.function_call_arguments.delta");
    assert_eq!(value["call_id"], "call_1");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(
            value["delta"].as_str().expect("tool delta is JSON text")
        )
        .expect("tool delta JSON"),
        json!({"cmd":"pwd"})
    );
}

#[test]
fn gemini_provider_core_stream_transform_rejects_invalid_and_unsupported_events() {
    let translator = GeminiTranslator;
    let invalid = translator.transform_stream_event(ProviderTransformInput::new(
        ProviderEndpoint::Responses,
        b"data: {not-json}\n\n".to_vec(),
    ));
    assert!(matches!(
        invalid.status(),
        crate::translator::TransformStatus::Rejected { .. }
    ));
    assert_eq!(
        invalid.status().reason(),
        Some("failed to parse Gemini SSE JSON")
    );

    let unsupported = translator.transform_stream_event(ProviderTransformInput::new(
        ProviderEndpoint::Responses,
        br#"data: {"candidates":[{"content":{"parts":[{"inlineData":{"mimeType":"image/png"}}]}}]}

"#,
    ));
    assert!(matches!(
        unsupported.status(),
        crate::translator::TransformStatus::Unsupported { .. }
    ));
    assert_eq!(
        unsupported.status().reason(),
        Some("Gemini SSE event does not contain a supported text or function-call delta")
    );
}

#[path = "gemini_stream_tests.rs"]
mod stream_expected;
