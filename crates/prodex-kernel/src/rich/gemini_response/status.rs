use crate::KernelError;
use crate::json_scan::{
    output::JsonOutput,
    raw::{last_member, nonblank_string},
};

use super::{GeminiResponseKernelInput, payload};

pub(super) fn write_failure(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    let reason = input.reason.unwrap_or_default();
    let Some(code) = finish_failure_code(reason) else {
        return output.append(b"null");
    };
    write_pair(
        output,
        code,
        "Gemini ended the stream with finishReason=",
        reason,
    )
}

pub(super) fn finish_failure_code(reason: &str) -> Option<&'static str> {
    match reason {
        "MALFORMED_FUNCTION_CALL" => Some("gemini_malformed_function_call"),
        "UNEXPECTED_TOOL_CALL" => Some("gemini_unexpected_tool_call"),
        "OTHER" => Some("gemini_finish_other"),
        "NO_IMAGE" => Some("gemini_no_image"),
        "SAFETY"
        | "RECITATION"
        | "LANGUAGE"
        | "BLOCKLIST"
        | "PROHIBITED_CONTENT"
        | "SPII"
        | "IMAGE_SAFETY"
        | "IMAGE_PROHIBITED_CONTENT" => Some("invalid_prompt"),
        _ => None,
    }
}

pub(super) fn write_incomplete(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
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
) -> Result<(), KernelError> {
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
) -> Result<(), KernelError> {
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
) -> Result<(), KernelError> {
    let reason = first_finish_reason(input.response.unwrap_or_default());
    output.append(reason.unwrap_or("null").as_bytes())
}

fn first_finish_reason(response: &str) -> Option<&str> {
    let root = payload::root_object(response)?;
    let candidates = last_member(root, "candidates")?;
    let first = payload::first_candidate(candidates)?;
    last_member(first, "finishReason").filter(|reason| nonblank_string(reason))
}
