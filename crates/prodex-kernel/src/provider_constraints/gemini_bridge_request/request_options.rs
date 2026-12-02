use super::super::gemini_request_json::{JsonOutput, member};
use super::GeminiBridgeRequestKernelInput;
use crate::KernelError::{self, InvalidInput};
use crate::json_scan::root_value_span;

type Result<T> = std::result::Result<T, KernelError>;

fn request(input: GeminiBridgeRequestKernelInput<'_>) -> Result<&[u8]> {
    let source = input.primary.ok_or(InvalidInput)?;
    Ok(&source[root_value_span(source).ok_or(InvalidInput)?])
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub(super) enum CandidateCountError {
    Conflict = 2,
    Snake = 3,
    Camel = 4,
}

impl CandidateCountError {
    pub(super) fn reason(self) -> &'static [u8] {
        match self {
            Self::Conflict => {
                br#""invalid_candidate_count: Gemini request fields `candidate_count` and `candidateCount` conflict""#
            }
            Self::Snake => {
                br#""invalid_candidate_count: Gemini request field `candidate_count` must be omitted, null, or 1""#
            }
            Self::Camel => {
                br#""invalid_candidate_count: Gemini request field `candidateCount` must be omitted, null, or 1""#
            }
        }
    }
}

pub(super) fn candidate_count_error(source: &[u8]) -> Option<CandidateCountError> {
    let snake = member(source, b"candidate_count").filter(|value| *value != b"null");
    let camel = member(source, b"candidateCount").filter(|value| *value != b"null");
    match (snake, camel) {
        (Some(snake), Some(camel)) if snake != camel => Some(CandidateCountError::Conflict),
        (Some(snake), _) if snake != b"1" => Some(CandidateCountError::Snake),
        (_, Some(camel)) if camel != b"1" => Some(CandidateCountError::Camel),
        _ => None,
    }
}

pub(super) fn validate_candidate_count(
    input: GeminiBridgeRequestKernelInput<'_>,
) -> Result<Vec<u8>> {
    let source = request(input)?;
    Ok(candidate_count_error(source)
        .map_or(b"null".as_slice(), CandidateCountError::reason)
        .to_vec())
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
