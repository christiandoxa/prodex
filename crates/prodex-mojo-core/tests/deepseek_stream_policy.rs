#![cfg(feature = "mojo-rich")]

use prodex_mojo_core::deepseek_stream_policy::{
    DeepSeekStreamToolArgumentsPlan, stream_tool_arguments_policy,
};

#[test]
fn validates_streamed_name_and_arguments() {
    assert_eq!(
        stream_tool_arguments_policy(Some(" \u{2003}shell\u{3000} "), " {\"cmd\":1} ").unwrap(),
        DeepSeekStreamToolArgumentsPlan::Valid
    );
    assert_eq!(
        stream_tool_arguments_policy(Some(" \u{2003} \u{3000}"), "{} ").unwrap(),
        DeepSeekStreamToolArgumentsPlan::MissingName
    );
    assert_eq!(
        stream_tool_arguments_policy(Some("shell"), "{bad").unwrap(),
        DeepSeekStreamToolArgumentsPlan::InvalidArguments
    );
    assert_eq!(
        stream_tool_arguments_policy(Some("shell"), "{\"x\":\"\\uZZZZ\"}").unwrap(),
        DeepSeekStreamToolArgumentsPlan::InvalidArguments
    );
    assert_eq!(
        stream_tool_arguments_policy(Some("shell"), "   ").unwrap(),
        DeepSeekStreamToolArgumentsPlan::Valid
    );
}

#[test]
fn missing_name_takes_precedence_and_scalar_arguments_are_valid() {
    assert_eq!(
        stream_tool_arguments_policy(None, "{}").unwrap(),
        DeepSeekStreamToolArgumentsPlan::MissingName
    );
    assert_eq!(
        stream_tool_arguments_policy(Some("shell"), "null").unwrap(),
        DeepSeekStreamToolArgumentsPlan::Valid
    );
    assert_eq!(
        stream_tool_arguments_policy(None, "{bad").unwrap(),
        DeepSeekStreamToolArgumentsPlan::MissingName
    );
}

#[test]
fn streamed_arguments_preserve_json_depth_unicode_and_number_bounds() {
    use DeepSeekStreamToolArgumentsPlan::{InvalidArguments, Valid};
    for (arguments, expected) in [
        (r#""\uD83D\uDE00""#, Valid),
        (r#""\uD83D""#, InvalidArguments),
        (r#""\uDE00""#, InvalidArguments),
        ("-1.79769313486231579e308", Valid),
        ("1.7976931348623158e308", InvalidArguments),
        ("0e999999", Valid),
        ("1e999999", InvalidArguments),
        ("1e-999999", Valid),
    ] {
        assert_eq!(
            stream_tool_arguments_policy(Some("shell"), arguments),
            Ok(expected),
            "{arguments:?}",
        );
    }
    for (depth, expected) in [(127, Valid), (128, InvalidArguments)] {
        let arguments = format!("{}0{}", "[".repeat(depth), "]".repeat(depth));
        assert_eq!(
            stream_tool_arguments_policy(Some("shell"), &arguments),
            Ok(expected),
            "depth={depth}",
        );
    }
}
