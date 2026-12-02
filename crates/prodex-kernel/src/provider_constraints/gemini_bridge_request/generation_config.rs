use super::super::gemini_request_json::{JsonOutput, member, string_body, write_sanitized_schema};
use super::GeminiBridgeRequestKernelInput;
use crate::KernelError::{self, InvalidInput};
use crate::gemini_thinking::{ThinkingSetting, setting};
use crate::json_scan::root_value_span;

type Result<T> = std::result::Result<T, KernelError>;

pub(super) fn generation_config(
    input: GeminiBridgeRequestKernelInput<'_>,
    capacity: usize,
) -> Result<Vec<u8>> {
    let (Some(original), Some(chat), Some(model)) =
        (input.primary, input.secondary, input.tertiary)
    else {
        return Err(InvalidInput);
    };
    if !matches!(input.kind, 0 | 1) || !model.starts_with(b"\"") || root_value_span(model).is_none()
    {
        return Err(InvalidInput);
    }
    let original = &original[root_value_span(original).ok_or(InvalidInput)?];
    let chat = &chat[root_value_span(chat).ok_or(InvalidInput)?];
    let mut output = JsonOutput::new(capacity);
    let write = write_config(&mut output, original, chat, model, input.quaternary);
    output.finish(write)
}

fn write_config(
    output: &mut JsonOutput,
    original: &[u8],
    chat: &[u8],
    model: &[u8],
    budget: Option<&[u8]>,
) -> Result<()> {
    output.append(b"{")?;
    let start = output.position();
    write_chat_fields(output, start, chat)?;
    if original.starts_with(b"{") {
        write_original_fields(output, start, original)?;
        write_text_format(output, start, original)?;
        write_thinking(output, start, original, model, budget)?;
    }
    output.append(b"}")
}

pub(super) fn write_translator(
    output: &mut JsonOutput,
    original: &[u8],
    model: &[u8],
) -> Result<()> {
    output.append(b"{")?;
    let start = output.position();
    write_chat_fields(output, start, original)?;
    write_original_fields(output, start, original)?;
    let response_format = member(original, b"response_format");
    let legacy_type = response_format.and_then(|format| member(format, b"type"));
    if legacy_type == Some(b"\"json_schema\"") {
        output.field(start, b"\"responseMimeType\":\"application/json\"")?;
        if let Some(schema) = response_format.and_then(|format| member(format, b"schema")) {
            output.field(start, b"\"responseJsonSchema\":")?;
            write_sanitized_schema(output, schema, 0)?;
        }
    } else if !write_text_format(output, start, original)?
        && legacy_type == Some(b"\"json_object\"")
    {
        output.field(start, b"\"responseMimeType\":\"application/json\"")?;
    }
    write_thinking(output, start, original, model, None)?;
    output.append(b"}")
}

fn write_chat_fields(output: &mut JsonOutput, start: usize, chat: &[u8]) -> Result<()> {
    for (name, field) in [
        (b"temperature".as_slice(), b"\"temperature\":".as_slice()),
        (b"top_p".as_slice(), b"\"topP\":".as_slice()),
        (b"max_tokens".as_slice(), b"\"maxOutputTokens\":".as_slice()),
    ] {
        if let Some(value) = member(chat, name) {
            output.raw_field(start, field, value)?;
        }
    }
    Ok(())
}

fn non_null(value: Option<&[u8]>) -> Option<&[u8]> {
    value.filter(|value| *value != b"null")
}

fn write_original_fields(output: &mut JsonOutput, start: usize, original: &[u8]) -> Result<()> {
    type FieldAlias = (&'static [u8], Option<&'static [u8]>, &'static [u8]);
    const FIELDS: &[FieldAlias] = &[
        (b"topK", Some(b"top_k"), b"\"topK\":"),
        (b"seed", None, b"\"seed\":"),
        (
            b"presencePenalty",
            Some(b"presence_penalty"),
            b"\"presencePenalty\":",
        ),
        (
            b"frequencyPenalty",
            Some(b"frequency_penalty"),
            b"\"frequencyPenalty\":",
        ),
        (
            b"responseMimeType",
            Some(b"response_mime_type"),
            b"\"responseMimeType\":",
        ),
        (
            b"responseSchema",
            Some(b"response_schema"),
            b"\"responseSchema\":",
        ),
        (
            b"responseJsonSchema",
            Some(b"response_json_schema"),
            b"\"responseJsonSchema\":",
        ),
        (
            b"responseModalities",
            Some(b"response_modalities"),
            b"\"responseModalities\":",
        ),
        (
            b"mediaResolution",
            Some(b"media_resolution"),
            b"\"mediaResolution\":",
        ),
        (
            b"audioTimestamp",
            Some(b"audio_timestamp"),
            b"\"audioTimestamp\":",
        ),
        (
            b"speechConfig",
            Some(b"speech_config"),
            b"\"speechConfig\":",
        ),
    ];
    for &(canonical, alias, field) in FIELDS {
        let value = non_null(member(original, canonical))
            .or_else(|| alias.and_then(|alias| non_null(member(original, alias))));
        if let Some(value) = value {
            output.raw_field(start, field, value)?;
        }
    }
    if member(original, b"candidateCount").or_else(|| member(original, b"candidate_count"))
        == Some(b"1")
    {
        output.field(start, b"\"candidateCount\":1")?;
    }
    let stop = member(original, b"stop")
        .or_else(|| member(original, b"stop_sequences"))
        .or_else(|| member(original, b"stopSequences"));
    if let Some(stop) = non_null(stop) {
        output.raw_field(start, b"\"stopSequences\":", stop)?;
    }
    Ok(())
}

fn write_text_format(output: &mut JsonOutput, start: usize, original: &[u8]) -> Result<bool> {
    let Some(format) = member(original, b"text").and_then(|text| member(text, b"format")) else {
        return Ok(false);
    };
    match member(format, b"type") {
        Some(b"\"json_object\"") => {
            output.field(start, b"\"responseMimeType\":\"application/json\"")?;
        }
        Some(b"\"json_schema\"") => {
            output.field(start, b"\"responseMimeType\":\"application/json\"")?;
            if let Some(schema) =
                member(format, b"schema").or_else(|| member(format, b"json_schema"))
            {
                output.raw_field(start, b"\"responseJsonSchema\":", schema)?;
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn write_thinking(
    output: &mut JsonOutput,
    start: usize,
    original: &[u8],
    model: &[u8],
    budget: Option<&[u8]>,
) -> Result<()> {
    let effort = member(original, b"reasoning")
        .and_then(|reasoning| member(reasoning, b"effort"))
        .and_then(string_body);
    match setting(string_body(model).unwrap_or_default(), effort) {
        ThinkingSetting::Disabled => output.field(
            start,
            b"\"thinkingConfig\":{\"includeThoughts\":false,\"thinkingBudget\":0}",
        ),
        ThinkingSetting::Level(level) => {
            output.field(
                start,
                b"\"thinkingConfig\":{\"includeThoughts\":true,\"thinkingLevel\":\"",
            )?;
            output.append(level.as_bytes())?;
            output.append(b"\"}")
        }
        ThinkingSetting::Budget(default_budget) => {
            let default_label;
            let value = match budget {
                Some(value) if root_value_span(value).is_some() => value,
                Some(_) => return Err(InvalidInput),
                None => {
                    default_label = default_budget.to_string();
                    default_label.as_bytes()
                }
            };
            output.field(
                start,
                b"\"thinkingConfig\":{\"includeThoughts\":true,\"thinkingBudget\":",
            )?;
            output.append(value)?;
            output.append(b"}")
        }
    }
}
