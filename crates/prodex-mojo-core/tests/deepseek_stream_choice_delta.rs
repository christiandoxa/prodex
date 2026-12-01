#![cfg(feature = "mojo-rich")]

use prodex_mojo_core::MojoError;
use prodex_mojo_core::rich::{DeepSeekKernelInput, DeepSeekKernelOperation, deepseek_kernel};

#[test]
fn stream_choice_delta_omits_only_empty_text_fields() {
    for (source, expected) in [
        (
            r#"{"delta":{"reasoning_content":"","refusal":" ","annotations":[{"type":"citation"}],"content":"","tool_calls":[]}}"#,
            br#"{"refusal":" ","annotations":[{"type":"citation"}],"tool_calls":[]}"#.as_slice(),
        ),
        (
            r#"{"delta":{"reasoning_content":"","refusal":"","content":""}}"#,
            br#"{}"#.as_slice(),
        ),
    ] {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::StreamChoiceDelta);
        input.input = Some(source);
        assert_eq!(
            deepseek_kernel(input).expect("DeepSeek stream projection"),
            expected
        );
    }
}

#[test]
fn stream_projections_preserve_last_literal_fields_and_root_framing() {
    use DeepSeekKernelOperation::{StreamChoiceDelta, StreamChunkMetadata, StreamToolCallDelta};

    for (operation, source, expected) in [
        (
            StreamChoiceDelta,
            r#" {"delta":{"content":"old","co\u006etent":"ignored","content":null,"annotations":"","tool_calls":[]}}"#,
            br#"{"annotations":"","content":null,"tool_calls":[]}"#.as_slice(),
        ),
        (
            StreamChunkMetadata,
            r#"{"model":"old","created":null,"model":"new","usage": { "tokens" : 2 }}"#,
            br#"{"model":"new","created":null,"usage":{ "tokens" : 2 }}"#.as_slice(),
        ),
        (
            StreamToolCallDelta,
            r#"{"function":{"name":"","arguments":false},"extra_content":{"google":{"thought_signature":"\u0041"}}}"#,
            br#"{"index":0,"name":"","arguments":false,"thought_signature":"\u0041"}"#.as_slice(),
        ),
    ] {
        let mut input = DeepSeekKernelInput::new(operation);
        input.input = Some(source);
        assert_eq!(deepseek_kernel(input).unwrap(), expected);

        let trailing = format!("{source} ");
        input.input = Some(&trailing);
        assert_eq!(deepseek_kernel(input), Err(MojoError::InvalidInput));
    }
}

#[test]
fn stream_response_metadata_keeps_raw_values_and_empty_text() {
    let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::StreamResponseMetadata);
    input.role = Some("assistant");
    input.metadata = Some(" null ");
    input.content = Some("");
    input.item = Some(r#"[{"status": "\u0041"}]"#);
    assert_eq!(
        deepseek_kernel(input).unwrap(),
        br#"{"assistant":{"logprobs": null ,"refusal":"","annotations":[{"status": "\u0041"}]}}"#,
    );

    input.item = Some("[1,]");
    assert_eq!(deepseek_kernel(input), Err(MojoError::InvalidInput));
}
