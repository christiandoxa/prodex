use super::super::gemini_request_json::{JsonOutput, member, string_has_non_space};
use super::builtin_tools::builtin_tool;
use super::request_options::{CandidateCountError, candidate_count_error};
use super::{GeminiBridgeRequestKernelInput, GeminiBridgeRequestOperation};
use crate::KernelError::{self, InvalidInput};
use crate::json_scan::{
    MAX_DEPTH,
    raw::{array_spans, object_spans},
    root_value_span,
};

type Result<T> = std::result::Result<T, KernelError>;

#[derive(Clone, Copy)]
enum Mode<'a> {
    Translator,
    ToolArray(Option<&'a [u8]>),
}

#[derive(Clone, Copy)]
enum FunctionPaths {
    Default,
    Nested,
}

#[derive(Clone, Copy)]
enum Validation<'a> {
    Accepted,
    LocalMedia,
    CandidateCount(CandidateCountError),
    ToolsArray,
    Tool { index: usize, issue: ToolIssue },
    ResponseFormat(&'a [u8]),
}

#[derive(Clone, Copy)]
#[repr(u8)]
enum ToolIssue {
    ToolObject = 6,
    FunctionObject = 7,
    FunctionNameNested = 8,
    FunctionNameFlat = 9,
    ParametersRequiredNested = 10,
    ParametersRequiredFlat = 11,
    ParametersObjectNested = 12,
    ParametersObjectFlat = 13,
    DescriptionNested = 14,
    DescriptionFlat = 15,
    Bridge = 16,
}

impl ToolIssue {
    fn reason_suffix(self) -> Option<&'static [u8]> {
        Some(match self {
            Self::ToolObject => b"]` must be an object\"",
            Self::FunctionObject => b"].function` must be an object\"",
            Self::FunctionNameNested => b"].function.name` must be a non-empty string\"",
            Self::FunctionNameFlat => b"].name` must be a non-empty string\"",
            Self::ParametersRequiredNested => b"].function.parameters` is required\"",
            Self::ParametersRequiredFlat => b"].parameters` is required\"",
            Self::ParametersObjectNested => b"].function.parameters` must be an object\"",
            Self::ParametersObjectFlat => b"].parameters` must be an object\"",
            Self::DescriptionNested => b"].function.description` must be a string\"",
            Self::DescriptionFlat => b"].description` must be a string\"",
            Self::Bridge => return None,
        })
    }
}

pub(super) fn validate(
    input: GeminiBridgeRequestKernelInput<'_>,
    capacity: usize,
) -> Result<Vec<u8>> {
    let mode = match input.operation {
        GeminiBridgeRequestOperation::ValidateTranslatorRequest => Mode::Translator,
        GeminiBridgeRequestOperation::ValidateToolArray => Mode::ToolArray(input.secondary),
        _ => return Err(InvalidInput),
    };
    let paths = match input.kind {
        0 => FunctionPaths::Default,
        1 => FunctionPaths::Nested,
        _ => return Err(InvalidInput),
    };
    let raw = input.primary.ok_or(InvalidInput)?;
    let source = &raw[root_value_span(raw).ok_or(InvalidInput)?];
    let plan = request_plan(source, paths, mode)?;
    let mut output = JsonOutput::new(capacity);
    let write = write_plan(&mut output, plan);
    output.finish(write)
}

fn request_plan<'a>(
    source: &'a [u8],
    paths: FunctionPaths,
    mode: Mode<'_>,
) -> Result<Validation<'a>> {
    if !source.starts_with(b"{") {
        return match mode {
            Mode::Translator => Ok(Validation::Accepted),
            Mode::ToolArray(_) => Err(InvalidInput),
        };
    }
    if matches!(mode, Mode::Translator) {
        if has_local_media(source, 0) {
            return Ok(Validation::LocalMedia);
        }
        if let Some(error) = candidate_count_error(source) {
            return Ok(Validation::CandidateCount(error));
        }
        if let Some(kind) = member(source, b"response_format")
            .and_then(|format| member(format, b"type"))
            .filter(|kind| {
                kind.starts_with(b"\"")
                    && !matches!(*kind, b"\"text\"" | b"\"json_object\"" | b"\"json_schema\"")
            })
        {
            return Ok(Validation::ResponseFormat(kind));
        }
    }
    tool_plan(source, paths, mode)
}

fn tool_plan<'a>(source: &'a [u8], paths: FunctionPaths, mode: Mode<'_>) -> Result<Validation<'a>> {
    let Some(tools) = member(source, b"tools") else {
        return Ok(Validation::Accepted);
    };
    if !tools.starts_with(b"[") {
        return Ok(Validation::ToolsArray);
    }
    let verified = if let Mode::ToolArray(Some(mask)) = mode {
        let slots = mask
            .strip_prefix(b"\"")
            .and_then(|mask| mask.strip_suffix(b"\""))
            .filter(|slots| slots.iter().all(|bit| matches!(bit, b'0' | b'1')))
            .ok_or(InvalidInput)?;
        let count = array_spans(tools, 0)?.try_fold(0, |count, entry| entry.map(|_| count + 1))?;
        if count != slots.len() {
            return Err(InvalidInput);
        }
        Some(slots)
    } else {
        None
    };
    for (index, span) in array_spans(tools, 0)?.enumerate() {
        let tool = &tools[span?];
        let issue = if !tool.starts_with(b"{") {
            Some(ToolIssue::ToolObject)
        } else if verified.is_some_and(|mask| mask.get(index) == Some(&b'1'))
            || (matches!(mode, Mode::ToolArray(_)) && has_local_media(tool, 0))
        {
            None
        } else if let Some(function) = member(tool, b"function") {
            if function.starts_with(b"{") {
                function_issue(function, FunctionPaths::Nested)
            } else {
                Some(ToolIssue::FunctionObject)
            }
        } else if member(tool, b"type") == Some(b"\"function\"") {
            function_issue(tool, paths)
        } else if builtin_tool(tool)? {
            None
        } else {
            Some(ToolIssue::Bridge)
        };
        if let Some(issue) = issue {
            return Ok(Validation::Tool { index, issue });
        }
    }
    Ok(Validation::Accepted)
}

fn function_issue(function: &[u8], paths: FunctionPaths) -> Option<ToolIssue> {
    if !member(function, b"name").is_some_and(string_has_non_space) {
        return Some(match paths {
            FunctionPaths::Default => ToolIssue::FunctionNameFlat,
            FunctionPaths::Nested => ToolIssue::FunctionNameNested,
        });
    }
    let Some(parameters) = member(function, b"parameters") else {
        return Some(match paths {
            FunctionPaths::Default => ToolIssue::ParametersRequiredFlat,
            FunctionPaths::Nested => ToolIssue::ParametersRequiredNested,
        });
    };
    if !parameters.starts_with(b"{") {
        return Some(match paths {
            FunctionPaths::Default => ToolIssue::ParametersObjectFlat,
            FunctionPaths::Nested => ToolIssue::ParametersObjectNested,
        });
    }
    if member(function, b"description")
        .is_some_and(|description| description != b"null" && !description.starts_with(b"\""))
    {
        return Some(match paths {
            FunctionPaths::Default => ToolIssue::DescriptionFlat,
            FunctionPaths::Nested => ToolIssue::DescriptionNested,
        });
    }
    None
}

fn has_local_media(value: &[u8], depth: usize) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    if value.starts_with(b"[") {
        return array_spans(value, depth + 1).is_ok_and(|mut items| {
            items.any(|item| item.is_ok_and(|item| has_local_media(&value[item], depth + 1)))
        });
    }
    if !value.starts_with(b"{") {
        return false;
    }
    let media = matches!(
        member(value, b"type"),
        Some(
            b"\"input_image\""
                | b"\"image_url\""
                | b"\"input_file\""
                | b"\"file\""
                | b"\"media\""
                | b"\"input_audio\""
                | b"\"input_video\""
        )
    );
    object_spans(value, depth + 1).is_ok_and(|mut members| {
        members.any(|member| {
            member.is_ok_and(|(key, item)| {
                (media
                    && matches!(
                        &value[key],
                        b"\"path\"" | b"\"file_path\"" | b"\"filePath\""
                    ))
                    || has_local_media(&value[item], depth + 1)
            })
        })
    })
}

fn write_plan(output: &mut JsonOutput, validation: Validation<'_>) -> Result<()> {
    let (tag, index, detail) = match validation {
        Validation::Accepted => (0, None, None),
        Validation::LocalMedia => (1, None, None),
        Validation::CandidateCount(error) => (error as u8, None, None),
        Validation::ToolsArray => (5, None, None),
        Validation::Tool { index, issue } => (issue as u8, Some(index), None),
        Validation::ResponseFormat(kind) => (17, None, Some(kind)),
    };
    let index = index.map_or_else(|| "-1".to_string(), |index| index.to_string());
    output.append(format!("{{\"tag\":{tag},\"index\":{index},\"detail\":").as_bytes())?;
    output.append(detail.unwrap_or(b"null"))?;
    output.append(b",\"reason\":")?;
    match validation {
        Validation::Accepted | Validation::LocalMedia => output.append(b"null")?,
        Validation::CandidateCount(error) => output.append(error.reason())?,
        Validation::ToolsArray => output.append(
            b"\"invalid_tool_declaration: Gemini request field `tools` must be an array\"",
        )?,
        Validation::Tool { issue, .. } => {
            if let Some(suffix) = issue.reason_suffix() {
                output.append(TOOL_REASON_PREFIX)?;
                output.append(index.as_bytes())?;
                output.append(suffix)?;
            } else {
                output.append(b"null")?;
            }
        }
        Validation::ResponseFormat(kind) => {
            // The legacy rejection is decoded by the caller as an invalid plan.
            output.append(TOOL_REASON_PREFIX)?;
            output.append(b"-1\"Gemini response_format type `")?;
            output.append(&kind[1..kind.len() - 1])?;
            output.append(b"` is not supported\"")?;
        }
    }
    output.append(b"}")
}

const TOOL_REASON_PREFIX: &[u8] = b"\"invalid_tool_declaration: Gemini request field `tools[";
