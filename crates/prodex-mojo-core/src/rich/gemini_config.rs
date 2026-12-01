use std::fmt::Write;

use crate::MojoError;
use crate::json::tree::JsonOutput;
use crate::json_scan::skip_whitespace;

/// Deterministic Gemini request-configuration transformations.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeminiConfigKernelOperation {
    ModelUsesThinkingLevel = 1,
    ThinkingConfig = 2,
    TextFormat = 3,
    ResponseFormat = 4,
    ContinuationMetadata = 5,
    ToolCallSignatures = 6,
    ValidateCandidateCount = 7,
}

/// Borrowed inputs for one bounded Gemini configuration transformation.
#[derive(Debug, Clone, Copy)]
pub struct GeminiConfigKernelInput<'a> {
    pub operation: GeminiConfigKernelOperation,
    pub primary: Option<&'a str>,
    pub secondary: Option<&'a str>,
    pub tertiary: Option<&'a str>,
    pub quaternary: Option<&'a str>,
    pub number: Option<u64>,
}

impl<'a> GeminiConfigKernelInput<'a> {
    pub const fn new(operation: GeminiConfigKernelOperation) -> Self {
        Self {
            operation,
            primary: None,
            secondary: None,
            tertiary: None,
            quaternary: None,
            number: None,
        }
    }
}

const GEMINI_CONFIG_KERNEL_MAX_BYTES: usize = 4 * 1024 * 1024;

fn input_bytes(input: &GeminiConfigKernelInput<'_>) -> Result<usize, MojoError> {
    [
        input.primary,
        input.secondary,
        input.tertiary,
        input.quaternary,
    ]
    .iter()
    .flatten()
    .try_fold(0_usize, |total, value| {
        total
            .checked_add(value.len())
            .ok_or(MojoError::InvalidInput)
    })
}

// Configuration fields are read from raw fragments. Delimiters are matched
// independently of JSON validity so schema bytes can be copied verbatim.
fn quoted_tail(raw: &[u8]) -> Option<&[u8]> {
    let mut tail = raw.strip_prefix(b"\"")?;
    while let Some((&byte, rest)) = tail.split_first() {
        match byte {
            b'\\' => tail = rest.split_first()?.1,
            b'"' => return Some(rest),
            _ => tail = rest,
        }
    }
    None
}

fn value_len(raw: &[u8]) -> Option<usize> {
    let &opening = raw.first()?;
    if opening == b'"' {
        return Some(raw.len() - quoted_tail(raw)?.len());
    }
    let closing = match opening {
        b'{' => b'}',
        b'[' => b']',
        _ => {
            let end = raw
                .iter()
                .position(|&byte| matches!(byte, b',' | b'}'))
                .unwrap_or(raw.len());
            return Some(
                raw[..end]
                    .iter()
                    .rposition(|&byte| !matches!(byte, b' ' | b'\n' | b'\r' | b'\t'))
                    .map_or(0, |index| index + 1),
            );
        }
    };
    let mut depth = 0;
    let mut tail = raw;
    while let Some((&byte, rest)) = tail.split_first() {
        if byte == b'"' {
            tail = quoted_tail(tail)?;
            continue;
        }
        if byte == opening {
            depth += 1;
        } else if byte == closing {
            depth -= 1;
            if depth == 0 {
                return Some(raw.len() - rest.len());
            }
        }
        tail = rest;
    }
    None
}

fn raw_field<'a>(raw: &'a str, key: &str) -> Option<&'a str> {
    let mut tail = raw.as_bytes();
    let mut depth = 0;
    while let Some((&byte, rest)) = tail.split_first() {
        match byte {
            b'"' => {
                let after = quoted_tail(tail)?;
                let end = tail.len() - after.len() - 1;
                if depth == 1
                    && &tail[1..end] == key.as_bytes()
                    && let Some(value) = skip_whitespace(after).strip_prefix(b":")
                {
                    let value = skip_whitespace(value);
                    if let Some(length) = value_len(value) {
                        let start = raw.len() - value.len();
                        return raw.get(start..start + length);
                    }
                }
                tail = after;
                continue;
            }
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        tail = rest;
    }
    None
}

fn uses_thinking_level(lowercase_model: &str) -> bool {
    ["gemini-4", "gemini-3", "gemma-3", "gemma-4"]
        .iter()
        .any(|marker| lowercase_model.contains(marker))
}

fn thinking(input: GeminiConfigKernelInput<'_>) -> Vec<u8> {
    let effort = input.secondary.unwrap_or_default();
    if ["none", "minimal"]
        .iter()
        .any(|level| effort.eq_ignore_ascii_case(level))
    {
        return br#"{"includeThoughts":false,"thinkingBudget":0}"#.to_vec();
    }
    let model = input.primary.unwrap_or_default().to_ascii_lowercase();
    if uses_thinking_level(&model) {
        let level = if effort.eq_ignore_ascii_case("low") {
            "LOW"
        } else if effort.eq_ignore_ascii_case("medium")
            || (effort.is_empty() && model.contains("gemini-4-argon"))
        {
            "MEDIUM"
        } else {
            "HIGH"
        };
        return format!(r#"{{"includeThoughts":true,"thinkingLevel":"{level}"}}"#).into_bytes();
    }

    let budget = match input.number {
        Some(budget) => budget,
        None if effort.eq_ignore_ascii_case("low") => 1_024,
        None if effort.eq_ignore_ascii_case("xhigh") => 24_576,
        None => 8_192,
    };
    format!(r#"{{"includeThoughts":true,"thinkingBudget":{budget}}}"#).into_bytes()
}

fn text_format(raw: &str) -> Result<Vec<u8>, MojoError> {
    const JSON_MIME: &[u8] = br#"{"responseMimeType":"application/json"}"#;
    match raw_field(raw, "type") {
        Some(r#""json_object""#) => Ok(JSON_MIME.to_vec()),
        Some(r#""json_schema""#) => {
            if let Some(schema) = raw_field(raw, "schema").or_else(|| raw_field(raw, "json_schema"))
            {
                let mut output = JsonOutput::default();
                write!(
                    output,
                    r#"{{"responseMimeType":"application/json","responseJsonSchema":{schema}}}"#
                )
                .map_err(|_| MojoError::Capacity)?;
                Ok(output.into_bytes())
            } else {
                Ok(JSON_MIME.to_vec())
            }
        }
        _ => Ok(b"{}".to_vec()),
    }
}

fn candidate_count(raw: &str) -> &'static [u8] {
    let [snake, camel] = ["candidate_count", "candidateCount"].map(|key| {
        raw_field(raw, key).filter(|value| !(value.len() == 4 && value.starts_with('n')))
    });
    if matches!((snake, camel), (Some(left), Some(right)) if left != right) {
        br#"{"conflict":true}"#
    } else if snake.is_some_and(|value| value != "1") {
        br#"{"invalidField":"candidate_count"}"#
    } else if camel.is_some_and(|value| value != "1") {
        br#"{"invalidField":"candidateCount"}"#
    } else {
        b"{}"
    }
}

/// Runs one bounded Gemini configuration transformation.
pub fn gemini_config_kernel(input: GeminiConfigKernelInput<'_>) -> Result<Vec<u8>, MojoError> {
    use GeminiConfigKernelOperation as Operation;

    if input_bytes(&input)? > GEMINI_CONFIG_KERNEL_MAX_BYTES {
        return Err(MojoError::InvalidInput);
    }
    let primary = input.primary.unwrap_or_default();
    match input.operation {
        Operation::ModelUsesThinkingLevel => Ok(uses_thinking_level(&primary.to_ascii_lowercase())
            .to_string()
            .into_bytes()),
        Operation::ThinkingConfig => Ok(thinking(input)),
        Operation::TextFormat => text_format(primary),
        Operation::ValidateCandidateCount => Ok(candidate_count(primary).to_vec()),
        Operation::ResponseFormat
        | Operation::ContinuationMetadata
        | Operation::ToolCallSignatures => Err(MojoError::InvalidInput),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_format_keeps_the_first_schema_span_verbatim() {
        let mut input = GeminiConfigKernelInput::new(GeminiConfigKernelOperation::TextFormat);
        input.primary = Some(
            r#"{"type":"json_schema","schema":[ {"name":"🚀]"} ],"schema":{},"json_schema":null}"#,
        );
        assert_eq!(
            gemini_config_kernel(input).unwrap(),
            r#"{"responseMimeType":"application/json","responseJsonSchema":[ {"name":"🚀]"} ]}"#
                .as_bytes()
        );
    }

    #[test]
    fn candidate_count_compares_aliases_before_validating_each_value() {
        let mut input =
            GeminiConfigKernelInput::new(GeminiConfigKernelOperation::ValidateCandidateCount);
        input.primary = Some(r#"{"candidate_count":1,"candidateCount":1.0}"#);
        assert_eq!(
            gemini_config_kernel(input).unwrap(),
            br#"{"conflict":true}"#
        );
        input.primary = Some(r#"{"candidate_count":null,"candidateCount":1.0}"#);
        assert_eq!(
            gemini_config_kernel(input).unwrap(),
            br#"{"invalidField":"candidateCount"}"#
        );
    }
}
