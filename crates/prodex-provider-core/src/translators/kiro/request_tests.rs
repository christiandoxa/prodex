//! Kiro request ownership characterization tests.

use super::request::kiro_provider_core_responses_request_body;
use super::*;
use serde_json::{Value, json};

#[test]
fn kiro_provider_core_preserves_chat_control_failure_matrix() {
    let defaults = kiro_provider_core_chat_completions_request_body(
        &serde_json::to_vec(&json!({
            "messages": [{"role": "user", "content": "hello"}],
            "stop": [],
            "temperature": 1,
            "top_p": 1,
            "presence_penalty": 0,
            "frequency_penalty": 0,
            "parallel_tool_calls": true
        }))
        .unwrap(),
    )
    .unwrap();
    let defaults: Value = serde_json::from_slice(&defaults).unwrap();
    for field in [
        "stop",
        "temperature",
        "top_p",
        "presence_penalty",
        "frequency_penalty",
        "parallel_tool_calls",
    ] {
        assert!(defaults.get(field).is_none(), "{field}");
    }

    for (field, value, code) in [
        ("stop", json!(["END"]), "unsupported_stop"),
        ("temperature", json!(0.5), "unsupported_temperature"),
        ("top_p", json!(0.5), "unsupported_top_p"),
        ("presence_penalty", json!(1), "unsupported_presence_penalty"),
        (
            "frequency_penalty",
            json!(1),
            "unsupported_frequency_penalty",
        ),
        ("seed", json!(7), "unsupported_seed"),
        (
            "parallel_tool_calls",
            json!(false),
            "unsupported_parallel_tool_calls",
        ),
        ("max_tokens", json!(0), "unsupported_token_limit"),
        ("max_tokens", json!(32), "unsupported_token_limit"),
    ] {
        let mut request = json!({"messages": [{"role": "user", "content": "hello"}]});
        request[field] = value;
        let error = kiro_provider_core_chat_completions_request_body(
            &serde_json::to_vec(&request).unwrap(),
        )
        .unwrap_err();
        assert_eq!(error.code, code, "{field}");
    }
}

#[test]
fn kiro_provider_core_rejects_unenforceable_responses_controls() {
    for (field, value, code) in [
        ("temperature", json!(1), "unsupported_generation_control"),
        ("max_output_tokens", json!(64), "unsupported_token_limit"),
        ("tool_choice", json!("required"), "unsupported_tool_choice"),
        (
            "tools",
            json!([{"type": "function", "name": "shell"}]),
            "unsupported_tools",
        ),
        (
            "web_search_options",
            json!({}),
            "unsupported_web_search_options",
        ),
    ] {
        let mut request = json!({"model": "auto", "input": "hello"});
        request[field] = value;
        let error = kiro_provider_core_responses_request_body(
            &serde_json::to_vec(&request).unwrap(),
            false,
        )
        .unwrap_err();
        assert_eq!(error.code, code, "{field}");
    }
}

#[cfg(feature = "mojo")]
#[test]
fn kiro_mojo_request_policy_keeps_surface_precedence_and_field_details() {
    let error = kiro_provider_core_responses_request_body(
        br#"{"model":"auto","input":"hello","temperature":1,"stop":["END"]}"#,
        false,
    )
    .unwrap_err();
    assert_eq!(error.code, "unsupported_generation_control");
    assert_eq!(
        error.message,
        "Kiro ACP does not expose the temperature control"
    );

    let error = kiro_provider_core_responses_request_body(
        br#"{"model":"auto","input":"hello","logprobs":"yes"}"#,
        false,
    )
    .unwrap_err();
    assert_eq!(error.code, "invalid_logprobs");

    let error = kiro_provider_core_chat_completions_request_body(
        br#"{"messages":[{"role":"user","content":"hello"}],"max_completion_tokens":0}"#,
    )
    .unwrap_err();
    assert_eq!(error.code, "unsupported_token_limit");
    assert_eq!(
        error.message,
        "Kiro max_completion_tokens must be a positive integer"
    );

    let error = kiro_provider_core_responses_request_body(
        br#"{"model":"auto","input":"hello","reasoning":{"other":true,"effort":"bogus"}}"#,
        false,
    )
    .unwrap_err();
    assert_eq!(error.code, "invalid_request");
    assert!(error.message.contains("reasoning.other"));

    assert!(
        kiro_provider_core_responses_request_body(
            br#"{"model":"auto","input":"hello","max_output_tokens":64}"#,
            true,
        )
        .is_ok()
    );
}

#[test]
fn kiro_provider_core_accepts_catalogued_none_reasoning_effort() {
    let request = json!({
        "model": "gpt-5.6-luna",
        "input": "hello",
        "reasoning": {"effort": "none"}
    });
    let body =
        kiro_provider_core_responses_request_body(&serde_json::to_vec(&request).unwrap(), false)
            .unwrap();

    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), request);
}

#[test]
fn kiro_provider_core_validates_responses_shaped_chat_requests() {
    let missing =
        kiro_provider_core_chat_completions_request_body(br#"{"model":"auto"}"#).unwrap_err();
    assert_eq!(missing.code, "missing_messages");

    let unsupported = kiro_provider_core_chat_completions_request_body(
        br#"{"model":"auto","input":"hello","web_search_options":{}}"#,
    )
    .unwrap_err();
    assert_eq!(unsupported.code, "unsupported_web_search_options");
}

#[test]
fn kiro_chat_request_legacy_tools_are_rewritten_in_mojo() {
    let error = kiro_provider_core_chat_completions_request_body(
        serde_json::to_vec(&json!({
            "model": "auto",
            "messages": [{"role": "user", "content": "hello"}],
            "functions": [{
                "name": " read_file ",
                "description": " Read a file ",
                "parameters": {"type": "object"}
            }]
        }))
        .unwrap()
        .as_slice(),
    )
    .unwrap_err();
    assert_eq!(error.code, "unsupported_tools");
    assert_eq!(
        error.message,
        "Kiro ACP owns its tool inventory and cannot execute external tools"
    );

    let error = kiro_provider_core_chat_completions_request_body(
        serde_json::to_vec(&json!({
            "model": "auto",
            "messages": [{"role": "user", "content": "hello"}],
            "function_call": {"name": " read_file "}
        }))
        .unwrap()
        .as_slice(),
    )
    .unwrap_err();
    assert_eq!(error.code, "unsupported_tool_choice");
    assert_eq!(
        error.message,
        "Kiro ACP owns tool selection and cannot honor tool_choice"
    );
}

#[test]
fn kiro_provider_core_maps_chat_messages_and_legacy_functions() {
    let tool = kiro_provider_core_responses_items_from_chat_message(&json!({
        "role": "tool",
        "tool_call_id": "call_1",
        "content": [{"text": "ok"}],
    }));
    assert_eq!(
        tool,
        vec![json!({
            "type": "function_call_output",
            "call_id": "call_1",
            "output": "ok",
        })]
    );

    let assistant = kiro_provider_core_responses_items_from_chat_message(&json!({
        "role": "assistant",
        "function_call": {"name": "read_file", "arguments": "{}"}
    }));
    assert_eq!(assistant[0]["type"], "function_call");
    assert_eq!(assistant[0]["call_id"], "read_file");

    assert_eq!(
        kiro_provider_core_tool_from_legacy_chat_function(&json!({
            "name": "read_file",
            "description": " Read a file ",
            "parameters": {"type": "object"}
        })),
        Some(json!({
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read a file",
                "parameters": {"type": "object"}
            }
        }))
    );
    assert_eq!(
        kiro_provider_core_tool_choice_from_legacy_chat_function_call(&json!({
            "name": "read_file"
        })),
        Some(json!({"type": "function", "function": {"name": "read_file"}}))
    );
    assert_eq!(
        kiro_provider_core_tool_choice_from_legacy_chat_function_call(&json!("auto")),
        Some(json!("auto"))
    );
    assert_eq!(
        kiro_provider_core_tool_from_legacy_chat_function(&json!({
            "name": "\u{2003}read_file\u{00a0}",
            "description": "\u{00a0} Read a file \u{2003}",
            "parameters": null,
        })),
        Some(json!({
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read a file",
                "parameters": null,
            }
        }))
    );
    assert_eq!(
        kiro_provider_core_tool_from_legacy_chat_function(&json!({
            "name": "\tread_file\t"
        })),
        Some(json!({"type": "function", "function": {"name": "read_file"}}))
    );
    for invalid in [
        json!({"name": " \u{2003} "}),
        json!({"name": 7}),
        json!("read_file"),
    ] {
        assert_eq!(
            kiro_provider_core_tool_from_legacy_chat_function(&invalid),
            None
        );
    }
    assert_eq!(
        kiro_provider_core_tool_choice_from_legacy_chat_function_call(&json!({
            "name": "\u{2003}read_file\u{00a0}"
        })),
        Some(json!({"type": "function", "function": {"name": "read_file"}}))
    );
    for invalid in [json!("required"), json!({"name": "\u{2003}"}), json!(false)] {
        assert_eq!(
            kiro_provider_core_tool_choice_from_legacy_chat_function_call(&invalid),
            None
        );
    }
}

#[test]
fn kiro_chat_request_joins_multiple_text_parts_as_valid_json() {
    let translated = kiro_provider_core_chat_completions_request_body(
        br#"{"model":"auto","messages":[{"role":"user","content":[
            {"type":"text","text":"first"},
            {"type":"text","text":" \u3000 "},
            {"type":"text","text":"second \"quote\""}]}]}"#,
    )
    .unwrap();
    let translated: Value = serde_json::from_slice(&translated).unwrap();
    assert_eq!(
        translated["input"],
        json!([{"type":"message","role":"user","content":[
            {"type":"input_text","text":"first\nsecond \"quote\""}
        ]}])
    );
}

#[test]
fn kiro_anthropic_request_joins_system_and_tool_result_text_as_valid_json() {
    let translated = kiro_provider_core_responses_request_body(
        br#"{"model":"auto","max_tokens":32,"system":[{"type":"text","text":"first"},
            {"type":"text","text":"second"}],"messages":[{"role":"user","content":[
            {"type":"tool_result","tool_use_id":"call_fixture","content":[
                {"type":"text","text":"one"},{"type":"text","text":"two \\path"}]}]}]}"#,
        true,
    )
    .unwrap();
    let translated: Value = serde_json::from_slice(&translated).unwrap();
    assert_eq!(
        translated["input"],
        json!([
            {"type":"message","role":"system","content":[
                {"type":"input_text","text":"first\nsecond"}]},
            {"type":"function_call_output","call_id":"call_fixture","output":"one\ntwo \\path"}
        ])
    );
}
