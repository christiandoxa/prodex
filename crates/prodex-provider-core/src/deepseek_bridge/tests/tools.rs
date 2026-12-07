use super::super::*;
use std::collections::BTreeSet;

#[test]
fn deepseek_provider_core_rtk_wrapped_tool_arguments_wraps_exec_commands() {
    let arguments = deepseek_provider_core_rtk_wrapped_tool_arguments(
        "exec",
        r#"{"cmd":"claw-compactor benchmark /workspace --json"}"#,
    );
    let arguments: serde_json::Value = serde_json::from_str(&arguments).unwrap();
    assert_eq!(
        arguments["cmd"],
        "rtk claw-compactor benchmark /workspace --json"
    );

    let arguments = deepseek_provider_core_rtk_wrapped_tool_arguments("shell", r#"{"cmd":"ls"}"#);
    let arguments: serde_json::Value = serde_json::from_str(&arguments).unwrap();
    assert_eq!(arguments["cmd"], "rtk ls");

    let arguments = deepseek_provider_core_rtk_wrapped_tool_arguments("exec", r#"{"cmd":"pwd"}"#);
    let arguments: serde_json::Value = serde_json::from_str(&arguments).unwrap();
    assert_eq!(arguments["cmd"], "pwd");
}

#[test]
fn deepseek_provider_core_validates_tool_choice_and_names() {
    let choice = serde_json::json!({"type": "function", "function": {"name": "demo_tool"}});
    let mut tool_names = BTreeSet::new();
    tool_names.insert("demo_tool".to_string());

    assert_eq!(
        deepseek_provider_core_function_tool_name(&choice),
        Some("demo_tool".to_string())
    );
    deepseek_provider_core_validate_tool_choice_name(&choice, "DeepSeek").unwrap();
    deepseek_provider_core_validate_tool_choice_shape(
        &serde_json::json!({"tool_choice": choice}),
        false,
        "DeepSeek",
    )
    .unwrap();
    deepseek_provider_core_validate_tool_choice_target(
        &serde_json::json!({"function": {"name": "demo_tool"}}),
        &tool_names,
        "DeepSeek",
    )
    .unwrap();

    assert!(
        deepseek_provider_core_validate_function_name("bad.name", "DeepSeek")
            .unwrap_err()
            .contains("DeepSeek function tool names must use only letters")
    );
}

#[test]
fn deepseek_provider_core_validates_tool_shapes() {
    deepseek_provider_core_validate_tools_shape(
            &serde_json::json!({
                "tools": [
                    {"type": "function", "function": {"name": "demo_tool", "strict": false}},
                    {"type": "custom", "name": "custom_tool", "format": {"type": "text"}},
                    {"type": "namespace", "name": "ns", "tools": [{"type": "function", "name": "call"}]},
                    {"type": "mcp_toolset", "server_name": "server", "allowed_tools": ["search"]},
                    {"type": "mcp_function", "name": "search", "input_schema": {}},
                    {"type": "web_fetch"}
                ]
            }),
            true,
            "DeepSeek",
        )
        .unwrap();
}

#[test]
fn deepseek_provider_core_rejects_invalid_tool_shapes() {
    assert!(
        deepseek_provider_core_validate_tools_shape(
            &serde_json::json!({"tools": {"type": "function"}}),
            false,
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek tools must be an array")
    );
    assert!(
        deepseek_provider_core_validate_tools_shape(
            &serde_json::json!({"tools": [{"type": "custom", "name": "x", "strict": true}]}),
            false,
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek custom tools cannot preserve strict=true")
    );
    assert!(
        deepseek_provider_core_validate_tools_shape(
            &serde_json::json!({"tools": [{"type": "namespace", "name": "ns", "tools": []}]}),
            false,
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek namespace tool `ns` requires at least one tool")
    );
    assert!(
        deepseek_provider_core_validate_tools_shape(
            &serde_json::json!({"tools": [{"type": "file_search"}]}),
            false,
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek tool type `file_search` is not supported")
    );
}

#[test]
fn deepseek_provider_core_identifies_tool_object_names_and_generic_tools() {
    let object_tool = serde_json::json!({"function": {"name": "nested"}});
    assert_eq!(
        deepseek_provider_core_tool_name_from_tool_object(object_tool.as_object().unwrap()),
        Some("nested".to_string())
    );

    assert!(deepseek_provider_core_is_generic_function_tool(
        &serde_json::json!({
            "type": "function",
            "function": {
                "name": "generic",
                "parameters": {"type": "object", "additionalProperties": true}
            }
        })
    ));
}

#[test]
fn deepseek_provider_core_applies_strict_function_schema() {
    let mut tool = serde_json::json!({
        "type": "function",
        "function": {
            "name": "lookup",
            "parameters": {
                "type": "object",
                "properties": {
                    "query": {"type": "string"},
                    "limit": {"type": "integer"}
                }
            }
        }
    });

    deepseek_provider_core_validate_function_parameters(&tool, "lookup", "DeepSeek").unwrap();
    deepseek_provider_core_apply_strict_function_schema(&mut tool, "DeepSeek").unwrap();

    let function = &tool["function"];
    assert_eq!(function["strict"], true);
    assert_eq!(function["parameters"]["required"][0], "limit");
    assert_eq!(function["parameters"]["required"][1], "query");
    assert_eq!(function["parameters"]["additionalProperties"], false);
}

#[test]
fn deepseek_provider_core_rejects_invalid_strict_function_schema() {
    assert!(
        deepseek_provider_core_validate_function_parameters(
            &serde_json::json!({
                "function": {"name": "lookup", "parameters": true}
            }),
            "lookup",
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek function tool `lookup` parameters must be an object")
    );

    let mut tool = serde_json::json!({
        "function": {
            "name": "lookup",
            "parameters": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "pattern": "^[a-z]+$"}
                }
            }
        }
    });

    assert!(
        deepseek_provider_core_apply_strict_function_schema(&mut tool, "DeepSeek")
            .unwrap_err()
            .contains("strict tool schema `lookup` could not be normalized")
    );
}

#[test]
fn deepseek_provider_core_dedups_function_tools() {
    let generic = serde_json::json!({
        "type": "function",
        "function": {
            "name": "lookup",
            "parameters": {"type": "object", "additionalProperties": true}
        }
    });
    let specific = serde_json::json!({
        "type": "function",
        "function": {
            "name": "lookup",
            "parameters": {"type": "object", "properties": {"query": {"type": "string"}}}
        }
    });

    let tools = deepseek_provider_core_dedup_and_validate_function_tools(
        vec![generic.clone(), generic.clone(), specific.clone()],
        false,
        "DeepSeek",
    )
    .unwrap();

    assert_eq!(tools, vec![specific]);
}

#[test]
fn deepseek_provider_core_validates_deduped_function_tools() {
    assert!(
        deepseek_provider_core_dedup_and_validate_function_tools(
            vec![serde_json::json!({
                "function": {"name": "lookup", "strict": true}
            })],
            false,
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek strict function tool `lookup` requires deepseek.strict_tools=true")
    );

    assert!(
            deepseek_provider_core_dedup_and_validate_function_tools(
                vec![
                    serde_json::json!({"function": {"name": "lookup", "parameters": {"type": "object", "properties": {"a": {"type": "string"}}}}}),
                    serde_json::json!({"function": {"name": "lookup", "parameters": {"type": "object", "properties": {"b": {"type": "string"}}}}}),
                ],
                false,
                "DeepSeek",
            )
            .unwrap_err()
            .contains("DeepSeek function tool name `lookup` is duplicated after translation")
        );

    let tools = deepseek_provider_core_dedup_and_validate_function_tools(
            vec![serde_json::json!({
                "function": {"name": "lookup", "parameters": {"type": "object", "properties": {"query": {"type": "string"}}}}
            })],
            true,
            "DeepSeek",
        )
        .unwrap();
    assert_eq!(tools[0]["function"]["strict"], true);
}

#[test]
fn deepseek_provider_core_rejects_invalid_tool_choice() {
    assert!(
        deepseek_provider_core_validate_tool_choice_shape(
            &serde_json::json!({"tool_choice": "weird"}),
            false,
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek tool_choice string `weird` is not supported")
    );
    assert!(
        deepseek_provider_core_validate_tool_choice_shape(
            &serde_json::json!({"tool_choice": {"type": "function"}}),
            false,
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek named tool_choice requires a function name")
    );
    assert!(
        deepseek_provider_core_validate_tool_choice_shape(
            &serde_json::json!({"tool_choice": {"type": "file_search"}}),
            false,
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek tool_choice type `file_search` is not supported")
    );
    let tool_names = BTreeSet::new();
    assert!(
        deepseek_provider_core_validate_tool_choice_target(
            &serde_json::json!({"function": {"name": "missing"}}),
            &tool_names,
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek named tool_choice `missing` does not match")
    );
}

#[test]
fn deepseek_provider_core_validates_web_search_options() {
    deepseek_provider_core_validate_web_search_options(
        &serde_json::json!({
            "search_context_size": "medium",
            "allowed_domains": ["example.com"],
            "user_location": {}
        }),
        "DeepSeek",
    )
    .unwrap();

    assert!(
        deepseek_provider_core_validate_web_search_options(
            &serde_json::json!({"search_context_size": "huge"}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek web_search search_context_size must be low, medium, or high")
    );
    assert!(
        deepseek_provider_core_validate_web_search_options(
            &serde_json::json!({"allowed_domains": [""]}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek web_search allowed_domains entries must be non-empty strings")
    );
    assert!(
        deepseek_provider_core_validate_web_search_options(
            &serde_json::json!({"user_location": true}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek web_search user_location must be an object")
    );
}

#[test]
fn deepseek_provider_core_validates_web_search_tool_context_size() {
    deepseek_provider_core_validate_web_search_tool_context_size(
        &serde_json::json!({
            "tools": [
                {"type": "function", "function": {"name": "lookup"}},
                {"type": "web_search_preview", "context_size": "low"},
                {"type": "web_search_preview_2025_03_11", "search_context_size": "high"}
            ]
        }),
        "DeepSeek",
    )
    .unwrap();

    assert!(
        deepseek_provider_core_validate_web_search_tool_context_size(
            &serde_json::json!({"tools": [{"type": "web_search", "context_size": "huge"}]}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek web_search context_size must be low, medium, or high")
    );
    assert!(
        deepseek_provider_core_validate_web_search_tool_context_size(
            &serde_json::json!({"tools": [{"type": "web_search", "context_size": true}]}),
            "DeepSeek",
        )
        .unwrap_err()
        .contains("DeepSeek web_search context_size must be low, medium, or high")
    );
}
