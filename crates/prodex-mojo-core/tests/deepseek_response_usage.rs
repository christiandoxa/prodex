#![cfg(feature = "mojo-rich")]

use prodex_mojo_core::MojoError;
use prodex_mojo_core::rich::{DeepSeekKernelInput, DeepSeekKernelOperation, deepseek_kernel};

fn map_usage(raw: &str, provider: &str) -> Vec<u8> {
    let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::ResponseUsage);
    input.role = Some(provider);
    input.usage = Some(raw);
    deepseek_kernel(input).expect("DeepSeek usage kernel")
}

#[test]
fn response_usage_maps_cache_and_reasoning_details() {
    assert_eq!(
        map_usage(
            r#"{
                "prompt_tokens": 11,
                "completion_tokens": 7,
                "total_tokens": 18,
                "prompt_cache_hit_tokens": 5,
                "prompt_cache_miss_tokens": 6,
                "completion_tokens_details": {"reasoning_tokens": 2}
            }"#,
            "deepseek",
        ),
        br#"{"input_tokens":11,"output_tokens":7,"total_tokens":18,"input_tokens_details":{"cached_tokens":5},"output_tokens_details":{"reasoning_tokens":2},"metadata":{"deepseek":{"prompt_cache_hit_tokens":5,"prompt_cache_miss_tokens":6}}}"#.to_vec()
    );
}

#[test]
fn response_usage_defaults_invalid_fields_and_saturates_missing_total() {
    assert_eq!(
        map_usage(
            r#"{
                "prompt_tokens": 18446744073709551615,
                "completion_tokens": 1,
                "total_tokens": 1.5,
                "prompt_cache_hit_tokens": "bad",
                "completion_tokens_details": {"reasoning_tokens": -1}
            }"#,
            "deepseek-test",
        ),
        br#"{"input_tokens":18446744073709551615,"output_tokens":1,"total_tokens":18446744073709551615}"#.to_vec()
    );
}

#[test]
fn response_usage_preserves_empty_and_named_metadata_keys() {
    let cases = [
        (
            "",
            r#"{"input_tokens":0,"output_tokens":0,"total_tokens":0,"input_tokens_details":{"cached_tokens":0},"metadata":{"":{"prompt_cache_hit_tokens":0,"prompt_cache_miss_tokens":7}}}"#,
        ),
        (
            "deepseek-test",
            r#"{"input_tokens":0,"output_tokens":0,"total_tokens":0,"input_tokens_details":{"cached_tokens":0},"metadata":{"deepseek-test":{"prompt_cache_hit_tokens":0,"prompt_cache_miss_tokens":7}}}"#,
        ),
    ];
    for (provider, expected) in cases {
        assert_eq!(
            map_usage(
                r#"{"prompt_cache_hit_tokens":0,"prompt_cache_miss_tokens":7}"#,
                provider
            ),
            expected.as_bytes(),
            "provider={provider:?}",
        );
    }
}

#[test]
fn response_usage_keeps_exact_root_framing_and_role_presence() {
    assert_eq!(
        map_usage(r#"{"prompt_tokens":1} "#, "deepseek"),
        br#"{"input_tokens":0,"output_tokens":0,"total_tokens":0}"#,
    );

    let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::ResponseUsage);
    input.usage = Some(r#"{"prompt_cache_hit_tokens":0000,"prompt_tokens":9223372036854775808}"#);
    assert_eq!(deepseek_kernel(input), Err(MojoError::InvalidInput));
    input.role = Some("");
    assert_eq!(
        deepseek_kernel(input).unwrap(),
        br#"{"input_tokens":9223372036854775808,"output_tokens":0,"total_tokens":9223372036854775808,"input_tokens_details":{"cached_tokens":0},"metadata":{"":{"prompt_cache_hit_tokens":0,"prompt_cache_miss_tokens":0}}}"#,
    );
}
