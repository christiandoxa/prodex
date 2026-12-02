use std::fmt::{self, Write};

use super::response::render;
use super::{
    KernelError, OpenAiCompatError, OpenAiCompatMessageInput, OpenAiCompatMessageKind,
    OpenAiCompatParameter, OpenAiCompatValidationInput, bounded_input_size,
};
use crate::json::openai_mapping_issue::{GENERIC_PARAMETERS, MappingIssue, diagnostic};
use crate::json::tree::JsonOutput;

const DEEPSEEK_PARAMETERS: [(&str, &str); 5] = [
    (
        "parallel_tool_calls=false",
        " does not expose a compatible parallel tool disable control",
    ),
    (
        "web_search_options",
        " v1 translator does not map Responses web search options",
    ),
    (
        "safety_identifier",
        " v1 translator does not forward Responses safety_identifier",
    ),
    (
        "tools[type!=function]",
        " v1 translator only forwards plain function tools on Responses",
    ),
    (
        "input[*].content[type!=text]",
        " v1 translator does not translate multimodal Responses input",
    ),
];

const GEMINI_PARAMETERS: [(&str, &str); 1] = [(
    "response_format.type",
    " v1 translator supports only text, json_object, and json_schema response formats",
)];

/// Validate already-decoded Responses request facts for Chat compatibility.
pub fn openai_compat_validate_request(
    input: OpenAiCompatValidationInput,
) -> Result<(), OpenAiCompatError> {
    use MappingIssue::*;
    bounded_input_size([Some(input.provider)])?;
    let issue = [
        (input.has_messages, Messages),
        (input.has_response_format, ResponseFormat),
        (input.has_reasoning, Reasoning),
        (input.has_previous_response_id, PreviousResponse),
        (input.has_text_format, TextFormat),
        (input.n_gt_one, MultipleChoices),
        (input.has_metadata, Metadata),
        (input.has_safety_identifier, SafetyIdentifier),
        (input.has_web_search_options, WebSearchOptions),
        (input.tools_non_function, NonFunctionTools),
        (input.tool_choice_invalid, ToolChoice),
        (input.parallel_tool_calls_false, ParallelToolsDisabled),
        (input.has_logprobs || input.has_top_logprobs, Logprobs),
        (input.has_stop_sequences, StopSequences),
        (input.input_custom_tool, InputCustomTool),
        (input.input_non_text, InputNonText),
    ]
    .into_iter()
    .find_map(|(present, issue)| present.then_some(issue));
    if let Some(issue) = issue {
        return Err(OpenAiCompatError::Rejected(diagnostic(
            input.provider,
            issue.reason(),
        )?));
    }
    Ok(())
}

/// Return the compatibility parameter report for the named provider.
pub fn openai_compat_supported_params(
    provider: &'static str,
) -> Result<Vec<OpenAiCompatParameter>, OpenAiCompatError> {
    let input_bytes = bounded_input_size([Some(provider)])?;
    let definitions = match provider {
        "DeepSeek" => &DEEPSEEK_PARAMETERS[..],
        "Gemini" => &GEMINI_PARAMETERS[..],
        _ => &GENERIC_PARAMETERS[..],
    };
    // The prior report wrote each field and reason with two separator bytes.
    let report_bytes = definitions
        .iter()
        .map(|(field, reason)| field.len() + provider.len() + reason.len() + 2)
        .sum::<usize>();
    if report_bytes > input_bytes * 8 + 8_192 {
        return Err(KernelError::Capacity.into());
    }
    let mut parameters = Vec::new();
    parameters
        .try_reserve_exact(definitions.len())
        .map_err(|_| KernelError::Capacity)?;
    for &(field, reason) in definitions {
        let reason = diagnostic(provider, reason)?;
        // Continue to recognize record separators in caller-supplied labels.
        if let Some((first, records)) = reason.split_once('\x1e') {
            parameters.push(OpenAiCompatParameter {
                field: field.to_owned(),
                reason: first.to_owned(),
            });
            for record in records.split('\x1e').filter(|record| !record.is_empty()) {
                let (field, reason) = record.split_once('\0').ok_or(KernelError::InvalidOutput)?;
                parameters
                    .try_reserve(1)
                    .map_err(|_| KernelError::Capacity)?;
                parameters.push(OpenAiCompatParameter {
                    field: field.to_owned(),
                    reason: reason.to_owned(),
                });
            }
        } else {
            parameters.push(OpenAiCompatParameter {
                field: field.to_owned(),
                reason,
            });
        }
    }
    Ok(parameters)
}

fn text_message(
    writer: &mut JsonOutput,
    text: &str,
    role: &str,
    call_id: Option<&str>,
) -> fmt::Result {
    writer.write_str(r#"{"content":"#)?;
    writer.quoted(text)?;
    writer.write_str(r#","role":"#)?;
    writer.quoted(role)?;
    if let Some(call_id) = call_id {
        writer.write_str(r#","tool_call_id":"#)?;
        writer.quoted(call_id)?;
    }
    writer.write_char('}')
}

/// Build one Chat Completions message using the caller's optional fields.
pub fn openai_compat_request_message(
    input: OpenAiCompatMessageInput<'_>,
) -> Result<Vec<u8>, OpenAiCompatError> {
    bounded_input_size([
        input.role,
        input.text,
        input.call_id,
        input.namespace,
        input.name,
        input.arguments,
    ])?;
    let text = input.text.unwrap_or_default();
    render(|writer| match input.kind {
        OpenAiCompatMessageKind::System => text_message(writer, text, "system", None),
        OpenAiCompatMessageKind::User => text_message(writer, text, "user", None),
        OpenAiCompatMessageKind::Role => {
            text_message(writer, text, input.role.unwrap_or("user"), None)
        }
        OpenAiCompatMessageKind::FunctionCallOutput => text_message(
            writer,
            text,
            "tool",
            Some(input.call_id.unwrap_or_default()),
        ),
        OpenAiCompatMessageKind::FunctionCall => {
            writer.write_str(
                r#"{"content":"","role":"assistant","tool_calls":[{"function":{"arguments":"#,
            )?;
            writer.quoted(input.arguments.unwrap_or("{}"))?;
            writer.write_str(r#","name":""#)?;
            if let Some(namespace) = input.namespace {
                writer.escaped(namespace)?;
                writer.write_char('.')?;
            }
            writer.escaped(input.name.unwrap_or_default())?;
            writer.write_str(r#""},"id":"#)?;
            writer.quoted(input.call_id.unwrap_or("call_1"))?;
            writer.write_str(r#","type":"function"}]}"#)
        }
    })
}
