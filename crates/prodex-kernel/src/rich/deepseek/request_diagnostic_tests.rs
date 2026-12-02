use super::*;
use DeepSeekRequestPolicyOperation::*;

#[test]
fn compiled_request_diagnostics_cover_every_rejection_and_success_tag() {
    let cases = [
        (
            RequestFields,
            1,
            "frequency_penalty is deprecated and is not forwarded by Prodex",
        ),
        (
            RequestFields,
            2,
            "presence_penalty is deprecated and is not forwarded by Prodex",
        ),
        (
            RequestFields,
            10,
            "n is not supported by this Responses adapter",
        ),
        (
            RequestFields,
            11,
            "seed is not supported by this Responses adapter",
        ),
        (
            RequestFields,
            12,
            "service_tier is not supported by this Responses adapter",
        ),
        (
            RequestFields,
            13,
            "prediction is not supported by this Responses adapter",
        ),
        (
            RequestFields,
            14,
            "logit_bias is not supported by this Responses adapter",
        ),
        (
            RequestFields,
            15,
            "functions is not supported by this Responses adapter",
        ),
        (
            RequestFields,
            16,
            "function_call is not supported by this Responses adapter",
        ),
        (RequestFields, 20, "include must be an array"),
        (RequestFields, 21, "store must be a boolean"),
        (
            RequestFields,
            22,
            "background responses are not supported by this Responses adapter",
        ),
        (RequestFields, 23, "background must be a boolean"),
        (
            RequestFields,
            24,
            "truncation=auto is not supported by this Responses adapter",
        ),
        (RequestFields, 25, "truncation `東京🔥` is not supported"),
        (RequestFields, 26, "truncation must be a string"),
        (
            RequestFields,
            27,
            "max_tool_calls is not supported by this Responses adapter",
        ),
        (RequestFields, 28, "text must be an object"),
        (
            RequestFields,
            29,
            "text.東京🔥 is not supported by this Responses adapter",
        ),
        (
            RequestFields,
            30,
            "does not expose a compatible parallel_tool_calls=false control",
        ),
        (RequestFields, 31, "parallel_tool_calls must be a boolean"),
        (RequestFields, 32, "stream_options must be an object"),
        (RequestFields, 33, "stream_options requires stream=true"),
        (RequestFields, 34, "stream_options.東京🔥 is not supported"),
        (
            RequestFields,
            35,
            "streaming adapter requires stream_options.include_usage=true",
        ),
        (
            RequestFields,
            36,
            "stream_options.include_usage must be a boolean",
        ),
        (RequestFields, 37, "modalities must be an array"),
        (
            RequestFields,
            38,
            "Responses adapter only supports text modality; audio/image/video modalities are not supported",
        ),
        (
            RequestFields,
            39,
            "Responses adapter does not support audio output",
        ),
        (
            BetaFields,
            1,
            "chat prefix completion requires the beta chat endpoint, which is outside this Responses adapter",
        ),
        (
            BetaFields,
            2,
            "FIM suffix completion requires the beta /completions endpoint, which is outside this Responses adapter",
        ),
        (
            BetaFields,
            3,
            "prompt completions require the beta /completions endpoint, which is outside this Responses adapter",
        ),
        (ReasoningShape, 1, "reasoning must be an object"),
        (
            ReasoningShape,
            2,
            "reasoning.東京🔥 is not supported by this Responses adapter",
        ),
        (ReasoningShape, 3, "reasoning.effort must be a string"),
        (ReasoningShape, 4, "reasoning_effort must be a string"),
        (PrimitiveCore, 1, "temperature must be a number"),
        (PrimitiveCore, 2, "top_p must be a number"),
        (
            PrimitiveCore,
            3,
            "max_output_tokens must be a positive integer",
        ),
        (PrimitiveCore, 4, "max_tokens must be a positive integer"),
        (
            PrimitiveCore,
            5,
            "max_completion_tokens must be a positive integer",
        ),
        (PrimitiveCore, 6, "logprobs must be a boolean"),
        (TopLogprobs, 1, "top_logprobs must be an integer"),
        (TopLogprobs, 2, "top_logprobs must be <= 20"),
        (TopLogprobs, 3, "top_logprobs requires logprobs=true"),
        (Stop, 1, "stop must be a string or array of strings"),
        (Stop, 2, "supports at most 16 stop sequences"),
        (Stop, 3, "stop sequences must be strings"),
        (
            ToolChoice,
            1,
            "tool_choice string `東京🔥` is not supported",
        ),
        (ToolChoice, 2, "tool_choice must be a string or object"),
        (ToolChoice, 3, "named tool_choice requires a function name"),
        (ToolChoice, 4, "tool_choice type `東京🔥` is not supported"),
        (
            ResponseFormatShape,
            3,
            "response_format must include a type",
        ),
        (
            ResponseFormatShape,
            4,
            "response_format type `東京🔥` is not supported",
        ),
        (MetadataShape, 1, "request metadata must be an object"),
        (MetadataShape, 2, "client_metadata must be an object"),
        (MetadataShape, 3, "prompt_cache_key must be a string"),
        (MetadataShape, 4, "prompt_cache_retention must be a string"),
    ];
    for provider in ["DeepSeek", "Kiro", "Gemini", "Provider🧭"] {
        for &(operation, tag, message) in &cases {
            assert_eq!(
                deepseek_request_diagnostic(operation, tag, provider, "東京🔥").unwrap(),
                Some(format!("{provider} {message}")),
                "{operation:?}/{tag}/{provider}",
            );
        }
        for operation in [
            RequestFields,
            BetaFields,
            ReasoningShape,
            PrimitiveCore,
            TopLogprobs,
            Stop,
            ToolChoice,
            ResponseFormatShape,
            MetadataShape,
        ] {
            assert_eq!(
                deepseek_request_diagnostic(operation, 0, provider, "").unwrap(),
                None
            );
            assert_eq!(
                deepseek_request_diagnostic(operation, -1, provider, ""),
                Err(KernelError::InvalidInput)
            );
            assert_eq!(
                deepseek_request_diagnostic(operation, i64::MAX, provider, ""),
                Err(KernelError::InvalidInput)
            );
        }
    }
    for (operation, tag) in [
        (ReasoningShape, 10),
        (ResponseFormatShape, 1),
        (ResponseFormatShape, 2),
        (MetadataShape, 256),
    ] {
        assert_eq!(
            deepseek_request_diagnostic(operation, tag, "Kiro", "high").unwrap(),
            None
        );
    }
    assert_eq!(
        deepseek_request_diagnostic(ToolsShape, 0, "Kiro", ""),
        Err(KernelError::InvalidInput)
    );
    let detail = "\"\\\n\0🧭".repeat(300);
    assert_eq!(
        deepseek_request_diagnostic(ToolChoice, 1, "Gemini", &detail).unwrap(),
        Some(format!(
            "Gemini tool_choice string `{detail}` is not supported"
        )),
    );
}
