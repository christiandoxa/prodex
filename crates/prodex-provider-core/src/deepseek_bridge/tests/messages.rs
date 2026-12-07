use super::super::*;
use std::collections::BTreeSet;

#[test]
fn deepseek_provider_core_responses_content_text_preserves_runtime_shape() {
    assert_eq!(
        deepseek_provider_core_responses_content_text(Some(&serde_json::json!("plain"))),
        "plain"
    );
    assert_eq!(
        deepseek_provider_core_responses_content_text_value(&serde_json::json!([
            "a",
            {"input_text": "b"},
            {"output_text": "c"},
            {"ignored": true}
        ])),
        "a\nb\nc"
    );
    assert_eq!(
        deepseek_provider_core_responses_content_text(Some(&serde_json::json!({"x": 1}))),
        "{\"x\":1}"
    );
    assert_eq!(deepseek_provider_core_responses_content_text(None), "");
}

#[test]
fn deepseek_provider_core_extracts_chat_assistant_messages_from_response() {
    let messages =
        deepseek_provider_core_chat_assistant_messages_from_response_value(&serde_json::json!({
            "choices": [{
                "message": {
                    "content": "",
                    "reasoning_content": "thinking",
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {
                            "name": "shell",
                            "arguments": "{\"cmd\":\"ls\"}"
                        }
                    }]
                }
            }]
        }));

    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[0]["content"], "");
    assert_eq!(messages[0]["reasoning_content"], "thinking");
    let arguments = messages[0]["tool_calls"][0]["function"]["arguments"]
        .as_str()
        .unwrap();
    let arguments: serde_json::Value = serde_json::from_str(arguments).unwrap();
    assert_eq!(arguments["cmd"], "rtk ls");
}

#[test]
fn deepseek_provider_core_omits_empty_chat_assistant_messages() {
    assert!(
        deepseek_provider_core_chat_assistant_messages_from_response_value(
            &serde_json::json!({"choices": [{"message": {"content": ""}}]})
        )
        .is_empty()
    );
    assert!(
        deepseek_provider_core_chat_assistant_messages_from_response_value(
            &serde_json::json!({"choices": []})
        )
        .is_empty()
    );
}

#[test]
fn deepseek_provider_core_merges_response_metadata() {
    let mut response = serde_json::json!({
        "id": "resp_1",
        "metadata": {
            "deepseek": {"existing": true},
            "keep": "yes"
        }
    });

    deepseek_provider_core_merge_response_metadata(
        &mut response,
        Some(serde_json::json!({
            "deepseek": {"added": true},
            "new": {"nested": 1}
        })),
    );

    assert_eq!(response["metadata"]["deepseek"]["existing"], true);
    assert_eq!(response["metadata"]["deepseek"]["added"], true);
    assert_eq!(response["metadata"]["keep"], "yes");
    assert_eq!(response["metadata"]["new"]["nested"], 1);

    deepseek_provider_core_merge_response_metadata(&mut response, Some(serde_json::json!(true)));
    assert_eq!(response["metadata"]["keep"], "yes");
}

#[test]
fn deepseek_provider_core_shapes_basic_chat_messages() {
    assert_eq!(
        deepseek_provider_core_system_message("rules"),
        serde_json::json!({"role": "system", "content": "rules"})
    );
    assert_eq!(
        deepseek_provider_core_user_message("hello"),
        serde_json::json!({"role": "user", "content": "hello"})
    );
}

#[test]
fn deepseek_provider_core_normalizes_thinking_tool_call_messages() {
    let mut messages = vec![
        serde_json::json!({
            "role": "assistant",
            "tool_calls": [{"id": "call_1"}]
        }),
        serde_json::json!({
            "role": "assistant",
            "content": null,
            "reasoning_content": "think",
            "tool_calls": [{"id": "call_2"}]
        }),
        serde_json::json!({"role": "user", "content": null}),
    ];

    deepseek_provider_core_normalize_thinking_tool_call_messages(&mut messages);

    assert_eq!(messages[0]["content"], "");
    assert_eq!(messages[0]["reasoning_content"], "");
    assert_eq!(messages[1]["content"], "");
    assert_eq!(messages[1]["reasoning_content"], "think");
    assert!(messages[2]["content"].is_null());
}

#[test]
fn deepseek_provider_core_repairs_tool_call_adjacency() {
    let mut messages = vec![
        serde_json::json!({
            "role": "assistant",
            "tool_calls": [
                {"id": "call_1", "type": "function"},
                {"id": "call_missing", "type": "function"}
            ]
        }),
        serde_json::json!({"role": "user", "content": "next"}),
        serde_json::json!({
            "role": "tool",
            "tool_call_id": "call_1",
            "content": "ok"
        }),
    ];

    deepseek_provider_core_repair_tool_call_adjacency(&mut messages);

    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0]["content"], "");
    assert_eq!(messages[0]["tool_calls"].as_array().unwrap().len(), 1);
    assert_eq!(messages[1]["role"], "tool");
    assert_eq!(messages[2]["role"], "user");
}

#[test]
fn deepseek_provider_core_extracts_history_replay_markers() {
    let history = vec![
        serde_json::json!({"role": "system", "content": "rules"}),
        serde_json::json!({
            "role": "assistant",
            "content": "already",
            "tool_calls": [
                {"id": "call_1"},
                {"id": ""}
            ]
        }),
        serde_json::json!({"role": "tool", "tool_call_id": "call_2", "content": "ok"}),
        serde_json::json!({"role": "developer", "content": "dev rules"}),
    ];

    assert!(deepseek_provider_core_history_has_system_message(
        &history, "rules"
    ));
    assert!(deepseek_provider_core_history_has_tool_call(
        &history, "call_1"
    ));
    assert_eq!(
        deepseek_provider_core_tool_call_ids(&history),
        BTreeSet::from(["call_1".to_string()])
    );
    assert_eq!(
        deepseek_provider_core_tool_output_call_ids(&history),
        BTreeSet::from(["call_2".to_string()])
    );
    assert_eq!(
        deepseek_provider_core_message_signatures(&history),
        BTreeSet::from([
            ("system".to_string(), "rules".to_string()),
            ("assistant".to_string(), "already".to_string()),
            ("system".to_string(), "dev rules".to_string()),
            ("tool".to_string(), "ok".to_string()),
        ])
    );

    assert_eq!(
        deepseek_provider_core_first_function_call_output_call_id(&serde_json::json!({
            "input": [
                {"type": "message", "content": "ignore"},
                {"type": "mcp_tool_result", "tool_call_id": "call_3", "content": "ok"}
            ]
        })),
        Some("call_3".to_string())
    );
}

#[test]
fn deepseek_provider_core_pushes_messages_from_response_items() {
    assert_eq!(deepseek_provider_core_chat_role("developer"), "system");
    assert_eq!(deepseek_provider_core_chat_role("critic"), "user");

    let mut messages = Vec::new();
    let replayed_tool_call_ids = BTreeSet::new();
    let replayed_tool_output_call_ids = BTreeSet::new();
    let replayed_message_signatures = BTreeSet::new();

    for item in [
        serde_json::json!({"type": "message", "role": "developer", "content": "rules"}),
        serde_json::json!({"type": "function_call", "call_id": "call_1", "name": "lookup", "arguments": "{\"q\":\"x\"}"}),
        serde_json::json!({"type": "custom_tool_call", "call_id": "call_2", "name": "apply_patch", "input": "*** Begin Patch\n*** End Patch"}),
        serde_json::json!({"type": "local_shell_call", "call_id": "call_3", "action": {"command": ["echo", "hi"], "timeout": 1}}),
        serde_json::json!({"type": "function_call_output", "call_id": "call_1", "output": "ok"}),
    ] {
        deepseek_provider_core_push_message_from_responses_item(
            &item,
            &mut messages,
            &replayed_tool_call_ids,
            &replayed_tool_output_call_ids,
            &replayed_message_signatures,
        );
    }

    assert_eq!(
        messages[0],
        serde_json::json!({"role": "system", "content": "rules"})
    );
    assert_eq!(messages[1]["tool_calls"][0]["function"]["name"], "lookup");
    assert_eq!(
        messages[2]["tool_calls"][0]["function"]["name"],
        "apply_patch"
    );
    assert_eq!(
        messages[3]["tool_calls"][0]["function"]["name"],
        "shell_command"
    );
    assert_eq!(
        messages[4],
        serde_json::json!({"role": "tool", "tool_call_id": "call_1", "content": "ok"})
    );
}

#[test]
fn compiled_deepseek_replay_emission_suppresses_duplicate_calls_and_recovers_only_new_mcp_output() {
    let item = serde_json::json!({
        "type": "mcp_call",
        "call_id": "call_mcp",
        "name": "mcp_lookup",
        "result": {"result": "東京🧭"},
    });
    let calls = BTreeSet::from(["call_mcp".to_string()]);
    let outputs = BTreeSet::new();
    let signatures = BTreeSet::from([("user".to_string(), "already".to_string())]);
    let mut messages = Vec::new();

    // Existing tool call cannot replay; a new MCP result may still be added.
    deepseek_provider_core_push_message_from_responses_item(
        &item,
        &mut messages,
        &calls,
        &outputs,
        &signatures,
    );
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "tool");
    assert_eq!(messages[0]["tool_call_id"], "call_mcp");
    assert!(!messages[0].to_string().contains("\"tool_calls\""));

    // Once both identities are in history, neither call nor result can emit.
    let outputs = BTreeSet::from(["call_mcp".to_string()]);
    deepseek_provider_core_push_message_from_responses_item(
        &item,
        &mut messages,
        &calls,
        &outputs,
        &signatures,
    );
    assert_eq!(messages.len(), 1);

    // A replayed call without result fields also cannot emit.
    deepseek_provider_core_push_message_from_responses_item(
        &serde_json::json!({"type":"mcp_call","call_id":"call_mcp","name":"mcp_lookup"}),
        &mut messages,
        &calls,
        &BTreeSet::new(),
        &signatures,
    );
    assert_eq!(messages.len(), 1);

    for item in [
        serde_json::json!({"type":"message","role":"user","content":"already"}),
        serde_json::json!({"type":"message","role":"user","content":" \u{2003} "}),
    ] {
        deepseek_provider_core_push_message_from_responses_item(
            &item,
            &mut messages,
            &calls,
            &outputs,
            &signatures,
        );
        assert_eq!(messages.len(), 1);
    }

    deepseek_provider_core_push_message_from_responses_item(
        &serde_json::json!({"type":"message","role":"user","content":"fresh 東京🧭"}),
        &mut messages,
        &calls,
        &outputs,
        &signatures,
    );
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1]["content"], "fresh 東京🧭");
}

#[test]
fn deepseek_provider_core_skips_replayed_response_items() {
    let mut messages = Vec::new();
    let replayed_tool_call_ids = BTreeSet::from(["call_1".to_string()]);
    let replayed_tool_output_call_ids = BTreeSet::from(["call_2".to_string()]);
    let replayed_message_signatures = BTreeSet::from([("user".to_string(), "already".to_string())]);

    for item in [
        serde_json::json!({"type": "message", "role": "user", "content": "already"}),
        serde_json::json!({"type": "function_call", "call_id": "call_1", "name": "lookup"}),
        serde_json::json!({"type": "function_call_output", "call_id": "call_2", "output": "ok"}),
        serde_json::json!({"type": "mcp_call", "call_id": "call_3", "name": "mcp_lookup", "result": {"ok": true}}),
    ] {
        deepseek_provider_core_push_message_from_responses_item(
            &item,
            &mut messages,
            &replayed_tool_call_ids,
            &replayed_tool_output_call_ids,
            &replayed_message_signatures,
        );
    }

    assert_eq!(messages.len(), 2);
    assert_eq!(
        messages[0]["tool_calls"][0]["function"]["name"],
        "mcp_lookup"
    );
    assert_eq!(messages[1]["role"], "tool");
    assert_eq!(messages[1]["tool_call_id"], "call_3");
}
