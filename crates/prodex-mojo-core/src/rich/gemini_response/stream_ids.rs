use std::fmt::Write as _;

use crate::MojoError;
use crate::json_scan::output::JsonOutput;

use super::{GeminiResponseKernelInput, GeminiResponseKernelOperation};

pub(super) fn write_uuid(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    use GeminiResponseKernelOperation::*;

    let (prefix, salt) = match input.operation {
        StreamOutputTextItemId => ("msg_gemini_", 1),
        StreamMediaItemId => ("msg_gemini_media_", 2),
        StreamCitationItemId => ("msg_gemini_citations_", 3),
        _ => return Err(MojoError::InvalidInput),
    };
    let request = input.sequence_number;
    let low = ((request.rotate_left(23) ^ salt) & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    write!(
        output,
        "\"{prefix}{:08x}-{:04x}-{:04x}-{:04x}-{:012x}\"",
        request >> 32,
        (request >> 16) & 0xffff,
        request & 0xffff,
        low >> 48,
        low & 0xffff_ffff_ffff,
    )
    .map_err(|_| MojoError::Capacity)
}

pub(super) fn write_fallback_id(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    match input.operation {
        GeminiResponseKernelOperation::StreamFallbackResponseId => {
            output.append(br#""resp_gemini_"#)?;
            output.unsigned(input.sequence_number)?;
        }
        GeminiResponseKernelOperation::StreamFallbackToolCallId => {
            output.append(br#""call_gemini_"#)?;
            output.unsigned(input.sequence_number)?;
            output.append(b"_")?;
            output.unsigned(input.summary_index)?;
        }
        _ => return Err(MojoError::InvalidInput),
    }
    output.append(b"\"")
}

pub(super) fn write_arguments_delta_policy(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    output.append(
        if matches!(input.name, Some("tool_search" | "apply_patch")) {
            b"false"
        } else {
            b"true"
        },
    )
}
