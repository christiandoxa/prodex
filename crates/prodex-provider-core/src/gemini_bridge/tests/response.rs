use super::super::{
    gemini_provider_core_buffered_responses_value_with_fallback_ids,
    gemini_provider_core_citation_text, gemini_provider_core_runtime_responses_value,
    gemini_provider_core_web_search_call_from_grounding,
};
use crate::{ProviderEndpoint, ProviderId, ProviderTransformResult, ProviderWireFormat};

#[test]
fn gemini_provider_core_web_search_call_from_grounding_opens_retrieved_context() {
    let response = serde_json::json!({
        "candidates": [{
            "groundingMetadata": {
                "groundingChunks": [{
                    "retrievedContext": {"uri": "https://context.example"}
                }]
            }
        }]
    });
    let item = gemini_provider_core_web_search_call_from_grounding(&response, "resp_2").unwrap();
    assert_eq!(item["action"]["type"], "open_page");
    assert_eq!(item["action"]["url"], "https://context.example");
}

#[test]
fn gemini_provider_core_response_media_projection_preserves_aliases_and_data_urls() {
    let response = serde_json::json!({
        "responseId": "resp_media_aliases",
        "modelVersion": "gemini-test",
        "candidates": [{
            "content": {"parts": [
                {"inline_data": {"mime_type": "image/webp", "data": "img"}},
                {"text": "data:audio/wav;base64,UklGRg=="},
                {"file_data": {"file_uri": "https://files.example/movie.MOV"}},
                {"inlineData": {"mimeType": "image/png", "data": "generated"}}
            ]},
            "finishReason": "STOP"
        }]
    });

    let value = gemini_provider_core_runtime_responses_value(
        &response,
        12,
        1234,
        "gemini-default",
        |_, _| None,
    );
    let content = &value["output"][0]["content"];
    assert!(content.as_array().unwrap().iter().any(|item| {
        item["type"] == "input_image" && item["image_url"] == "data:image/webp;base64,img"
    }));
    assert!(content.as_array().unwrap().iter().any(|item| {
        item["text"]
            .as_str()
            .is_some_and(|text| text.contains("audio/wav"))
    }));
    assert!(content.as_array().unwrap().iter().any(|item| {
        item["text"]
            .as_str()
            .is_some_and(|text| text.contains("video/quicktime"))
    }));
    assert!(
        value["output"].as_array().unwrap().iter().any(|item| {
            item["type"] == "image_generation_call" && item["result"] == "generated"
        })
    );
}

#[test]
fn gemini_grounding_preserves_alias_dedupe_and_query_contracts() {
    let response = serde_json::json!({
        "candidates": [{
            "finishReason": "STOP",
            "groundingMetadata": {
                "webSearchQueries": [7, "query", ""],
                "groundingChunks": [
                    {"web": {"uri": "   ", "url": "https://must-not-fallback.example"}},
                    {"retrievedContext": {
                        "retrievedUrl": "https://dup.example",
                        "title": "First",
                        "urlRetrievalStatus": "OK"
                    }},
                    {"web": {"url": "https://dup.example", "title": "Later"}}
                ]
            },
            "citationMetadata": {
                "citationSources": [{
                    "retrieved_url": "https://citation.example",
                    "title": " ",
                    "url_retrieval_status": {"state": "ready"}
                }]
            },
            "urlContextMetadata": {
                "url_metadata": [{
                    "url": "https://url.example",
                    "status": 0
                }]
            }
        }]
    });
    let item =
        gemini_provider_core_web_search_call_from_grounding(&response, "resp_alias").unwrap();
    assert_eq!(item["action"]["type"], "search");
    assert_eq!(item["action"]["queries"], serde_json::json!(["query", ""]));
    assert_eq!(
        item["action"]["sources"],
        serde_json::json!([
            {
                "type": "url",
                "url": "https://dup.example",
                "title": "First",
                "status": "OK"
            },
            {
                "type": "url",
                "url": "https://citation.example",
                "status": {"state": "ready"}
            },
            {
                "type": "url",
                "url": "https://url.example",
                "status": 0
            }
        ])
    );

    let query_only = serde_json::json!({
        "candidates": [{
            "groundingMetadata": {"webSearchQueries": ["only query"]}
        }]
    });
    let item =
        gemini_provider_core_web_search_call_from_grounding(&query_only, "resp_query").unwrap();
    assert_eq!(item["action"]["type"], "search");
    assert_eq!(item["action"]["queries"], serde_json::json!(["only query"]));
    assert_eq!(item["action"]["sources"], serde_json::json!([]));

    assert_eq!(
        gemini_provider_core_citation_text(&serde_json::json!({
            "candidates": [{
                "citationMetadata": {
                    "citations": [{"uri": "https://citation.example"}]
                }
            }]
        })),
        None
    );
}

#[test]
fn gemini_citations_sort_and_deduplicate_the_complete_rendered_line() {
    let response = serde_json::json!({
        "candidates": [{
            "finishReason": "STOP",
            "citationMetadata": {"citations": [
                {"uri": "https://example.com/z"},
                {"title": "雪", "uri": "https://example.com/a"},
                {"uri": "(雪) https://example.com/a"},
                {"uri": "\u{3000}"},
                {"title": "\u{0085}", "uri": "https://example.com/a"}
            ]}
        }]
    });
    assert_eq!(
        gemini_provider_core_citation_text(&response).as_deref(),
        Some(
            "Citations:\n(雪) https://example.com/a\nhttps://example.com/a\nhttps://example.com/z"
        ),
    );
}

#[test]
fn gemini_grounding_keeps_raw_status_bytes_and_checks_tree_spans() {
    use crate::mojo_json::Document;
    use prodex_mojo_core::MojoError;
    use prodex_mojo_core::json::{GeminiGroundingOperation, gemini_grounding};

    let response = serde_json::json!({
        "candidates": [{
            "urlContextMetadata": {
                "urlMetadata": [{"url": "https://example.com/source", "status": "雪"}]
            }
        }]
    });
    let mut document = Document::default();
    document.borrowed_shape(&response);
    let status = document
        .nodes
        .iter()
        .position(|node| node.key == "status")
        .unwrap();
    let raw = r#""\u96ea""#;
    document.nodes[status].raw_length = raw.len();
    assert_eq!(
        gemini_grounding(&document.nodes, raw, GeminiGroundingOperation::WebSearchCall, Some("resp_test")).unwrap(),
        br#"{"type":"web_search_call","id":"ws_resp_test","status":"completed","action":{"type":"open_page","url":"https://example.com/source","sources":[{"type":"url","url":"https://example.com/source","status":"\u96ea"}]}}"#,
    );

    document.nodes[status].raw_start = 1;
    document.nodes[status].raw_length = 2;
    assert_eq!(
        gemini_grounding(
            &document.nodes,
            "雪",
            GeminiGroundingOperation::WebSearchCall,
            Some("resp_test")
        ),
        Err(MojoError::InvalidInput),
    );
}

#[test]
fn gemini_provider_core_buffered_response_preserves_content_grounding_and_order() {
    let response = serde_json::json!({
        "responseId": "resp_grounded",
        "modelVersion": "gemini-test",
        "candidates": [{
            "content": {"parts": [
                {"text": "visible"},
                {"executableCode": {"language": "PYTHON", "code": "print(1)"}},
                {"inlineData": {"mimeType": "image/png", "data": "abc123"}},
                {"functionCall": {
                    "id": "call_tool",
                    "name": "tool",
                    "args": {"value": 1}
                }}
            ]},
            "finishReason": "STOP",
            "citationMetadata": {
                "citations": [{"title": "Source", "uri": "https://example.com/source"}]
            },
            "groundingMetadata": {
                "webSearchQueries": ["prodex gemini"],
                "groundingChunks": [{
                    "web": {"title": "Ground", "uri": "https://example.com/ground"}
                }]
            }
        }]
    });

    let value = gemini_provider_core_runtime_responses_value(
        &response,
        12,
        1234,
        "gemini-default",
        |_, _| None,
    );

    assert_eq!(
        value["output"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["type"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec![
            "message",
            "image_generation_call",
            "function_call",
            "web_search_call",
            "message"
        ]
    );
    assert_eq!(value["output"][0]["type"], "message");
    assert_eq!(value["output"][0]["content"][0]["type"], "output_text");
    assert!(
        value["output"][0]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Gemini executable code")
    );
    assert_eq!(value["output"][0]["content"][1]["type"], "input_image");
    assert_eq!(value["output"][1]["type"], "image_generation_call");
    assert_eq!(value["output"][2]["type"], "function_call");
    assert_eq!(value["output"][2]["call_id"], "call_tool");
    assert_eq!(value["output"][3]["type"], "web_search_call");
    assert_eq!(
        value["output"][4]["content"][0]["text"],
        "Citations:\n(Source) https://example.com/source"
    );
}

#[test]
fn gemini_provider_core_buffered_response_suppresses_visible_text_across_tool_calls() {
    let response = serde_json::json!({
        "responseId": "resp_tool_text",
        "candidates": [{
            "content": {"parts": [
                {"text": "hidden before"},
                {"functionCall": null},
                {"text": "hidden after"}
            ]}
        }]
    });
    let value = gemini_provider_core_buffered_responses_value_with_fallback_ids(
        &response,
        None,
        |_, _| None,
        || "resp_fallback".to_string(),
        |_| "call_fallback".to_string(),
    );

    assert_eq!(value["output"].as_array().unwrap().len(), 1);
    assert_eq!(value["output"][0]["type"], "function_call");
    assert_eq!(value["output"][0]["name"], "tool_call");

    let plain = gemini_provider_core_buffered_responses_value_with_fallback_ids(
        &serde_json::json!({
            "responseId": "resp_plain_text",
            "candidates": [{"content": {"parts": [{"text": "visible"}]}}]
        }),
        None,
        |_, _| None,
        || "resp_fallback".to_string(),
        |_| "call_fallback".to_string(),
    );
    assert_eq!(plain["output"][0]["content"][0]["text"], "visible");
}

#[test]
fn gemini_provider_core_buffered_response_reuses_translated_only_with_preserved_ids() {
    let translated = ProviderTransformResult::lossless(
        ProviderId::Gemini,
        ProviderEndpoint::Responses,
        ProviderWireFormat::OpenAiResponses,
        ProviderWireFormat::GeminiGenerateContent,
        br#"{"id":"translated"}"#.to_vec(),
    );
    let valid = serde_json::json!({
        "responseId": "resp_valid",
        "candidates": [{"content": {"parts": [{"text": "visible"}]}}]
    });
    let reused = gemini_provider_core_buffered_responses_value_with_fallback_ids(
        &valid,
        Some(&translated),
        |_, _| None,
        || "resp_fallback".to_string(),
        |_| "call_fallback".to_string(),
    );
    assert_eq!(reused["id"], "translated");

    let missing_call_id = serde_json::json!({
        "responseId": "resp_invalid",
        "candidates": [{"content": {"parts": [{
            "functionCall": {"name": "tool", "args": {}}
        }]}}]
    });
    let rebuilt = gemini_provider_core_buffered_responses_value_with_fallback_ids(
        &missing_call_id,
        Some(&translated),
        |_, _| None,
        || "resp_fallback".to_string(),
        |_| "call_fallback".to_string(),
    );
    assert_eq!(rebuilt["id"], "resp_invalid");
    assert_eq!(rebuilt["output"][0]["call_id"], "call_fallback");
}

#[test]
fn gemini_provider_core_citation_only_response_is_not_marked_empty() {
    let response = serde_json::json!({
        "responseId": "resp_citation_only",
        "candidates": [{
            "finishReason": "STOP",
            "citationMetadata": {
                "citations": [{"uri": "https://example.com/source"}]
            }
        }]
    });

    let value = gemini_provider_core_runtime_responses_value(
        &response,
        13,
        1235,
        "gemini-default",
        |_, _| None,
    );

    assert!(value.get("status").is_none());
    assert_eq!(
        value["output"][1]["content"][0]["text"],
        "Citations:\nhttps://example.com/source"
    );
}

#[test]
fn gemini_provider_core_buffered_response_preserves_unicode_usage_and_citation_metadata() {
    let response = serde_json::json!({
        "responseId": "resp_unicode",
        "modelVersion": "gemini-test",
        "candidates": [{
            "content": {"parts": [{"text": "こんにちは 🙂"}, {"text": "tail"}]},
            "finishReason": "STOP",
            "citationMetadata": {"citations": [
                {"title": "東京", "uri": "https://example.com/tokyo"},
                {"title": "A", "uri": "https://example.com/a"},
                {"title": "A", "uri": "https://example.com/a"}
            ]}
        }],
        "usageMetadata": {
            "promptTokenCount": 11,
            "candidatesTokenCount": 2,
            "totalTokenCount": 13,
            "cachedContentTokenCount": 3,
            "thoughtsTokenCount": 1,
            "toolUsePromptTokenCount": 4
        }
    });

    let value = gemini_provider_core_runtime_responses_value(
        &response,
        14,
        1236,
        "gemini-default",
        |_, _| None,
    );

    assert_eq!(
        value,
        serde_json::json!({
            "id": "resp_unicode",
            "object": "response",
            "model": "gemini-test",
            "created_at": 1236,
            "output": [
                {
                    "type": "message",
                    "role": "assistant",
                    "content": [{"type": "output_text", "text": "こんにちは 🙂tail"}]
                },
                {
                    "type": "web_search_call",
                    "id": "ws_resp_unicode",
                    "status": "completed",
                    "action": {
                        "type": "open_page",
                        "url": "https://example.com/tokyo",
                        "sources": [
                            {"type": "url", "url": "https://example.com/tokyo", "title": "東京"},
                            {"type": "url", "url": "https://example.com/a", "title": "A"}
                        ]
                    }
                },
                {
                    "type": "message",
                    "role": "assistant",
                    "content": [{
                        "type": "output_text",
                        "text": "Citations:\n(A) https://example.com/a\n(東京) https://example.com/tokyo"
                    }]
                }
            ],
            "usage": {
                "input_tokens": 11,
                "input_tokens_details": {"cached_tokens": 3, "tool_tokens": 4},
                "output_tokens": 2,
                "output_tokens_details": {"reasoning_tokens": 1},
                "total_tokens": 13
            },
            "metadata": {"gemini": {
                "usageMetadata": {
                    "promptTokenCount": 11,
                    "candidatesTokenCount": 2,
                    "totalTokenCount": 13,
                    "cachedContentTokenCount": 3,
                    "thoughtsTokenCount": 1,
                    "toolUsePromptTokenCount": 4
                },
                "finishReason": "STOP",
                "citationMetadata": {"citations": [
                    {"title": "東京", "uri": "https://example.com/tokyo"},
                    {"title": "A", "uri": "https://example.com/a"},
                    {"title": "A", "uri": "https://example.com/a"}
                ]}
            }}
        })
    );
}

#[test]
fn gemini_provider_core_buffered_response_defaults_wrong_type_fields() {
    let response = serde_json::json!({
        "responseId": 8,
        "id": false,
        "modelVersion": [],
        "model": null,
        "candidates": {"content": {"parts": [{"text": "ignored"}]}},
        "usageMetadata": "wrong-type",
        "promptFeedback": ["wrong-type"]
    });

    let value = gemini_provider_core_runtime_responses_value(
        &response,
        15,
        1237,
        "gemini-default",
        |_, _| None,
    );

    assert_eq!(
        value,
        serde_json::json!({
            "id": "resp_gemini_15",
            "object": "response",
            "model": "gemini-default",
            "created_at": 1237,
            "output": [],
            "status": "failed",
            "error": {
                "code": "gemini_empty_response",
                "message": "Gemini returned no visible response content."
            },
            "usage": {
                "input_tokens": 0,
                "input_tokens_details": {"cached_tokens": 0, "tool_tokens": 0},
                "output_tokens": 0,
                "output_tokens_details": {"reasoning_tokens": 0},
                "total_tokens": 0
            },
            "metadata": {"gemini": {
                "usageMetadata": "wrong-type",
                "promptFeedback": ["wrong-type"]
            }}
        })
    );
}

#[test]
fn gemini_provider_core_buffered_response_preserves_incomplete_and_failed_statuses() {
    let incomplete = gemini_provider_core_runtime_responses_value(
        &serde_json::json!({
            "responseId": "resp_incomplete",
            "candidates": [{
                "content": {"parts": [{"text": "partial"}]},
                "finishReason": "MAX_TOKENS"
            }]
        }),
        16,
        1238,
        "gemini-default",
        |_, _| None,
    );
    assert_eq!(incomplete["status"], "incomplete");
    assert_eq!(
        incomplete["incomplete_details"],
        serde_json::json!({
            "reason": "max_output_tokens",
            "message": "Gemini stopped because it reached the maximum output token limit."
        })
    );
    assert_eq!(incomplete["output"][0]["content"][0]["text"], "partial");

    let failed = gemini_provider_core_runtime_responses_value(
        &serde_json::json!({
            "responseId": "resp_blocked",
            "promptFeedback": {"blockReason": "SAFETY"},
            "candidates": [{
                "content": {"parts": [{"text": "hidden"}]},
                "finishReason": "STOP"
            }]
        }),
        17,
        1239,
        "gemini-default",
        |_, _| None,
    );
    assert_eq!(failed["status"], "failed");
    assert_eq!(failed["error"]["code"], "gemini_prompt_blocked");
    assert_eq!(
        failed["error"]["message"],
        "Gemini blocked the prompt: SAFETY"
    );
}

#[test]
fn gemini_provider_core_buffered_response_handles_large_inputs_and_rejects_oversized_inputs() {
    let large_text = "x".repeat(5 * 1024 * 1024);
    let response = serde_json::json!({
        "responseId": "resp_large",
        "candidates": [{"content": {"parts": [{"text": large_text}]}}]
    });
    let value = gemini_provider_core_runtime_responses_value(
        &response,
        18,
        1240,
        "gemini-default",
        |_, _| None,
    );
    assert_eq!(value["output"][0]["content"][0]["text"], large_text);
    assert!(value.get("status").is_none());

    let oversized_text =
        "x".repeat(prodex_mojo_core::rich::GEMINI_BUFFERED_RESPONSE_MAX_INPUT_BYTES + 1);
    let oversized = serde_json::json!({
        "responseId": "resp_oversized",
        "candidates": [{"content": {"parts": [{"text": oversized_text}]}}]
    });
    let value = gemini_provider_core_runtime_responses_value(
        &oversized,
        19,
        1241,
        "gemini-default",
        |_, _| None,
    );
    assert_eq!(value["status"], "failed");
    assert_eq!(value["error"]["code"], "gemini_response_too_large");
    assert_eq!(value["output"], serde_json::json!([]));
}
