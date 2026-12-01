use super::super::gemini_request_json::{JsonOutput, member};
use super::GeminiBridgeRequestKernelInput;
use crate::MojoError::{self, InvalidInput};
use crate::json_scan::root_value_span;

type Result<T> = std::result::Result<T, MojoError>;

fn request(input: GeminiBridgeRequestKernelInput<'_>) -> Result<&[u8]> {
    let source = input.primary.ok_or(InvalidInput)?;
    Ok(&source[root_value_span(source).ok_or(InvalidInput)?])
}

pub(super) fn validate_candidate_count(
    input: GeminiBridgeRequestKernelInput<'_>,
) -> Result<Vec<u8>> {
    let source = request(input)?;
    let snake = member(source, b"candidate_count").filter(|value| *value != b"null");
    let camel = member(source, b"candidateCount").filter(|value| *value != b"null");
    let result: &[u8] = match (snake, camel) {
        (Some(snake), Some(camel)) if snake != camel => {
            br#""invalid_candidate_count: Gemini request fields `candidate_count` and `candidateCount` conflict""#
        }
        (Some(snake), _) if snake != b"1" => {
            br#""invalid_candidate_count: Gemini request field `candidate_count` must be omitted, null, or 1""#
        }
        (_, Some(camel)) if camel != b"1" => {
            br#""invalid_candidate_count: Gemini request field `candidateCount` must be omitted, null, or 1""#
        }
        _ => b"null",
    };
    Ok(result.to_vec())
}

pub(super) fn tool_config(
    input: GeminiBridgeRequestKernelInput<'_>,
    capacity: usize,
) -> Result<Vec<u8>> {
    let source = request(input)?;
    let Some(choice) = member(source, b"tool_choice") else {
        return Ok(b"null".to_vec());
    };
    match choice {
        b"\"none\"" => return Ok(br#"{"functionCallingConfig":{"mode":"NONE"}}"#.to_vec()),
        b"\"required\"" => return Ok(br#"{"functionCallingConfig":{"mode":"ANY"}}"#.to_vec()),
        _ => {}
    }
    let Some(name) = member(choice, b"function")
        .and_then(|function| member(function, b"name"))
        .filter(|name| name.starts_with(b"\""))
        .or_else(|| member(choice, b"name").filter(|name| name.starts_with(b"\"")))
    else {
        return Ok(b"null".to_vec());
    };
    let mut output = JsonOutput::new(capacity);
    output.append(br#"{"functionCallingConfig":{"mode":"ANY","allowedFunctionNames":["#)?;
    output.append(name)?;
    output.append(b"]}}")?;
    output.finish(Ok(()))
}
