//! Provider-labelled diagnostics for DeepSeek request-policy plans.

use super::DeepSeekRequestPolicyOperation;
use crate::KernelError;

/// Returns a rejection message, or `None` for a successful plan.
/// Unsupported operations and unknown plan tags fail explicitly.
pub fn deepseek_request_diagnostic(
    operation: DeepSeekRequestPolicyOperation,
    tag: i64,
    provider_label: &str,
    detail: &str,
) -> Result<Option<String>, KernelError> {
    use DeepSeekRequestPolicyOperation::*;

    const UNSUPPORTED: &str = " is not supported by this Responses adapter";
    let plain = |text| [text, "", ""];
    let [prefix, detail, suffix] = match (operation, tag) {
        (
            RequestFields | BetaFields | ReasoningShape | PrimitiveCore | TopLogprobs | Stop
            | ToolChoice | ResponseFormatShape | MetadataShape,
            0,
        )
        | (ReasoningShape, 10)
        | (ResponseFormatShape, 1 | 2)
        | (MetadataShape, 256) => return Ok(None),
        (RequestFields, 1) => {
            plain("frequency_penalty is deprecated and is not forwarded by Prodex")
        }
        (RequestFields, 2) => {
            plain("presence_penalty is deprecated and is not forwarded by Prodex")
        }
        (RequestFields, 10..=16) => {
            let field = [
                "n",
                "seed",
                "service_tier",
                "prediction",
                "logit_bias",
                "functions",
                "function_call",
            ][(tag - 10) as usize];
            [field, "", UNSUPPORTED]
        }
        (RequestFields, 20) => plain("include must be an array"),
        (RequestFields, 21) => plain("store must be a boolean"),
        (RequestFields, 22) => {
            plain("background responses are not supported by this Responses adapter")
        }
        (RequestFields, 23) => plain("background must be a boolean"),
        (RequestFields, 24) => plain("truncation=auto is not supported by this Responses adapter"),
        (RequestFields, 25) => ["truncation `", detail, "` is not supported"],
        (RequestFields, 26) => plain("truncation must be a string"),
        (RequestFields, 27) => plain("max_tool_calls is not supported by this Responses adapter"),
        (RequestFields, 28) => plain("text must be an object"),
        (RequestFields, 29) => ["text.", detail, UNSUPPORTED],
        (RequestFields, 30) => {
            plain("does not expose a compatible parallel_tool_calls=false control")
        }
        (RequestFields, 31) => plain("parallel_tool_calls must be a boolean"),
        (RequestFields, 32) => plain("stream_options must be an object"),
        (RequestFields, 33) => plain("stream_options requires stream=true"),
        (RequestFields, 34) => ["stream_options.", detail, " is not supported"],
        (RequestFields, 35) => {
            plain("streaming adapter requires stream_options.include_usage=true")
        }
        (RequestFields, 36) => plain("stream_options.include_usage must be a boolean"),
        (RequestFields, 37) => plain("modalities must be an array"),
        (RequestFields, 38) => plain(
            "Responses adapter only supports text modality; audio/image/video modalities are not supported",
        ),
        (RequestFields, 39) => plain("Responses adapter does not support audio output"),
        (BetaFields, 1) => plain(
            "chat prefix completion requires the beta chat endpoint, which is outside this Responses adapter",
        ),
        (BetaFields, 2) => plain(
            "FIM suffix completion requires the beta /completions endpoint, which is outside this Responses adapter",
        ),
        (BetaFields, 3) => plain(
            "prompt completions require the beta /completions endpoint, which is outside this Responses adapter",
        ),
        (ReasoningShape, 1) => plain("reasoning must be an object"),
        (ReasoningShape, 2) => ["reasoning.", detail, UNSUPPORTED],
        (ReasoningShape, 3) => plain("reasoning.effort must be a string"),
        (ReasoningShape, 4) => plain("reasoning_effort must be a string"),
        (PrimitiveCore, 1) => plain("temperature must be a number"),
        (PrimitiveCore, 2) => plain("top_p must be a number"),
        (PrimitiveCore, 3) => plain("max_output_tokens must be a positive integer"),
        (PrimitiveCore, 4) => plain("max_tokens must be a positive integer"),
        (PrimitiveCore, 5) => plain("max_completion_tokens must be a positive integer"),
        (PrimitiveCore, 6) => plain("logprobs must be a boolean"),
        (TopLogprobs, 1) => plain("top_logprobs must be an integer"),
        (TopLogprobs, 2) => plain("top_logprobs must be <= 20"),
        (TopLogprobs, 3) => plain("top_logprobs requires logprobs=true"),
        (Stop, 1) => plain("stop must be a string or array of strings"),
        (Stop, 2) => plain("supports at most 16 stop sequences"),
        (Stop, 3) => plain("stop sequences must be strings"),
        (ToolChoice, 1) => ["tool_choice string `", detail, "` is not supported"],
        (ToolChoice, 2) => plain("tool_choice must be a string or object"),
        (ToolChoice, 3) => plain("named tool_choice requires a function name"),
        (ToolChoice, 4) => ["tool_choice type `", detail, "` is not supported"],
        (ResponseFormatShape, 3) => plain("response_format must include a type"),
        (ResponseFormatShape, 4) => ["response_format type `", detail, "` is not supported"],
        (MetadataShape, 1) => plain("request metadata must be an object"),
        (MetadataShape, 2) => plain("client_metadata must be an object"),
        (MetadataShape, 3) => plain("prompt_cache_key must be a string"),
        (MetadataShape, 4) => plain("prompt_cache_retention must be a string"),
        _ => return Err(KernelError::InvalidInput),
    };

    render_message([provider_label, " ", prefix, detail, suffix]).map(Some)
}

pub(super) fn render_message<const N: usize>(segments: [&str; N]) -> Result<String, KernelError> {
    let capacity = segments
        .iter()
        .try_fold(0_usize, |length, part| length.checked_add(part.len()))
        .ok_or(KernelError::Capacity)?;
    let mut message = String::new();
    message
        .try_reserve_exact(capacity)
        .map_err(|_| KernelError::Capacity)?;
    for segment in segments {
        message.push_str(segment);
    }
    Ok(message)
}

/// Renders a DeepSeek Responses request rejection using the matching policy diagnostic.
pub fn deepseek_request_issue_message(issue: i64, detail: &str) -> Result<String, KernelError> {
    use DeepSeekRequestPolicyOperation::*;

    let (operation, tag) = match issue {
        1 => (RequestFields, 30),
        2 => (ResponseFormatShape, 4),
        3 => return render_message(["DeepSeek user_id must be a string"]),
        4 => {
            return render_message([
                "DeepSeek user_id must use only letters, numbers, underscores, or dashes and be at most 512 bytes",
            ]);
        }
        5..=8 => (ReasoningShape, issue - 4),
        9 => return render_message(["DeepSeek reasoning effort is not supported"]),
        10..=15 => (PrimitiveCore, issue - 9),
        16..=18 => (TopLogprobs, issue - 15),
        19..=21 => (Stop, issue - 18),
        _ => return Err(KernelError::InvalidInput),
    };
    deepseek_request_diagnostic(operation, tag, "DeepSeek", detail)?
        .ok_or(KernelError::InvalidOutput)
}

#[cfg(test)]
#[path = "request_diagnostic_tests.rs"]
mod tests;
