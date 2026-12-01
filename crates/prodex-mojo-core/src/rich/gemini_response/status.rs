use crate::MojoError;
use crate::json_scan::{
    output::JsonOutput,
    raw::{array_entries, last_member, nonblank_string},
    root_value_span,
};

use super::GeminiResponseKernelInput;

pub(super) fn write_failure(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    let reason = input.reason.unwrap_or_default();
    let code = match reason {
        "MALFORMED_FUNCTION_CALL" => "gemini_malformed_function_call",
        "UNEXPECTED_TOOL_CALL" => "gemini_unexpected_tool_call",
        "OTHER" => "gemini_finish_other",
        "NO_IMAGE" => "gemini_no_image",
        "SAFETY"
        | "RECITATION"
        | "LANGUAGE"
        | "BLOCKLIST"
        | "PROHIBITED_CONTENT"
        | "SPII"
        | "IMAGE_SAFETY"
        | "IMAGE_PROHIBITED_CONTENT" => "invalid_prompt",
        _ => return output.append(b"null"),
    };
    write_pair(
        output,
        code,
        "Gemini ended the stream with finishReason=",
        reason,
    )
}

pub(super) fn write_incomplete(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    if input.reason != Some("MAX_TOKENS") {
        return output.append(b"null");
    }
    output.append(
        br#"["max_output_tokens","Gemini stopped because it reached the maximum output token limit."]"#,
    )
}

pub(super) fn write_prompt_feedback(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    write_pair(
        output,
        "gemini_prompt_blocked",
        "Gemini blocked the prompt: ",
        input.reason.unwrap_or_default(),
    )
}

fn write_pair(
    output: &mut JsonOutput,
    code: &str,
    prefix: &str,
    reason: &str,
) -> Result<(), MojoError> {
    output.append(br#"[""#)?;
    output.append(code.as_bytes())?;
    output.append(br#"",""#)?;
    output.append(prefix.as_bytes())?;
    output.escaped(reason)?;
    output.append(br#""]"#)
}

pub(super) fn write_raw_finish_reason(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    let reason = first_finish_reason(input.response.unwrap_or_default());
    output.append(reason.unwrap_or("null").as_bytes())
}

fn first_finish_reason(response: &str) -> Option<&str> {
    let root = response.get(root_value_span(response.as_bytes())?)?;
    let candidates = last_member(root, "candidates")?;
    let first = array_entries(candidates, 0).ok()?.next()?.ok()?;
    last_member(first, "finishReason").filter(|reason| nonblank_string(reason))
}
