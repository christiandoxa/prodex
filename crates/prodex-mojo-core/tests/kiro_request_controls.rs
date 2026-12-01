#![cfg(feature = "mojo-rich")]

use prodex_mojo_core::MojoError;
use prodex_mojo_core::rich::kiro_strip_external_tool_controls_json;

#[test]
fn preserves_surviving_kiro_request_order_and_unicode() {
    let input = r#"{"model":"claude-模型","input":"café 🐈","tools":[{"name":"shell"}],"functions":[{"name":"shell"}],"parallel_tool_calls":true,"tool_choice":"auto","metadata":{"z":1}}"#;
    assert_eq!(
        kiro_strip_external_tool_controls_json(input, false).unwrap(),
        r#"{"model":"claude-模型","input":"café 🐈","parallel_tool_calls":true,"tool_choice":"auto","metadata":{"z":1}}"#
            .as_bytes()
            .to_vec()
    );
}

#[test]
fn removes_all_sub_agent_external_tool_controls() {
    let input = r#"{"model":"auto","input":"inspect","metadata":{"scope":"界"},"parallel_tool_calls":true,"tool_choice":"auto","tools":[],"functions":[],"function_call":"auto","web_search_options":{}}"#;
    assert_eq!(
        kiro_strip_external_tool_controls_json(input, true).unwrap(),
        r#"{"model":"auto","input":"inspect","metadata":{"scope":"界"}}"#
            .as_bytes()
            .to_vec()
    );
}

#[test]
fn rejects_invalid_kiro_request_controls_input() {
    assert_eq!(
        kiro_strip_external_tool_controls_json("[]", false),
        Err(MojoError::InvalidInput)
    );
    assert_eq!(
        kiro_strip_external_tool_controls_json(r#"{"input":}"#, false),
        Err(MojoError::InvalidInput)
    );
}

#[test]
fn strips_canonical_fields_and_keeps_original_values_and_duplicate_order() {
    let input = r#" { "tools" : [], "metadata" : { "a": 1 }, "metadata" : [ "雪" ], "function_call" : "auto", "t\u006fols":[] } "#;
    assert_eq!(
        kiro_strip_external_tool_controls_json(input, false).unwrap(),
        r#"{"metadata":{ "a": 1 },"metadata":[ "雪" ],"function_call":"auto","t\u006fols":[]}"#
            .as_bytes(),
    );
}
