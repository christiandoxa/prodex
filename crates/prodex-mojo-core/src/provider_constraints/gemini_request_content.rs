use super::gemini_request_json::{JsonOutput, write_sanitized_schema};
use super::system_instruction;
use crate::{MojoError, json_scan::scan_value};

mod function_schema;

const GEMINI_REQUEST_CONTENT_MAX_BYTES: usize = 4 * 1024 * 1024;

/// Deterministic JSON-shaping operations for Gemini request translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum GeminiRequestContentOperation {
    SanitizeSchema = 1,
    SanitizeFunctionSchema = 2,
    ToolDeclaration = 8,
    SystemInstructionFromRequest = 11,
}

/// Borrowed JSON or JSON-string inputs for one bounded Gemini request operation.
#[derive(Debug, Clone, Copy)]
pub struct GeminiRequestContentKernelInput<'a> {
    pub operation: GeminiRequestContentOperation,
    pub primary: Option<&'a [u8]>,
    pub secondary: Option<&'a [u8]>,
    pub tertiary: Option<&'a [u8]>,
    pub quaternary: Option<&'a [u8]>,
    pub kind: i64,
}

impl<'a> GeminiRequestContentKernelInput<'a> {
    pub const fn new(operation: GeminiRequestContentOperation) -> Self {
        Self {
            operation,
            primary: None,
            secondary: None,
            tertiary: None,
            quaternary: None,
            kind: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum GeminiFunctionToolSource {
    None,
    Nested,
    Flat,
}

/// A present nested declaration is authoritative, including when it is malformed.
pub fn gemini_function_tool_source(
    nested_present: bool,
    tool_type: Option<&str>,
) -> Result<GeminiFunctionToolSource, MojoError> {
    Ok(match (nested_present, tool_type) {
        (true, _) => GeminiFunctionToolSource::Nested,
        (false, Some("function")) => GeminiFunctionToolSource::Flat,
        (false, _) => GeminiFunctionToolSource::None,
    })
}

fn output_capacity(input: &GeminiRequestContentKernelInput<'_>) -> Result<usize, MojoError> {
    let total = [
        input.primary,
        input.secondary,
        input.tertiary,
        input.quaternary,
    ]
    .into_iter()
    .flatten()
    .try_fold(0_usize, |total, value| {
        if value.len() > GEMINI_REQUEST_CONTENT_MAX_BYTES {
            return Err(MojoError::InvalidInput);
        }
        total
            .checked_add(value.len())
            .ok_or(MojoError::InvalidInput)
    })?;
    let multiplier = match input.operation {
        GeminiRequestContentOperation::SanitizeSchema
        | GeminiRequestContentOperation::SanitizeFunctionSchema => 8,
        _ => 3,
    };
    total
        .checked_mul(multiplier)
        .and_then(|value| value.checked_add(1024))
        .ok_or(MojoError::InvalidInput)
}

fn write_tool_declaration(input: GeminiRequestContentKernelInput<'_>) -> Vec<u8> {
    let fields = [
        Some((b"{\"name\":".as_slice(), input.primary.unwrap_or_default())),
        input
            .secondary
            .map(|description| (b",\"description\":".as_slice(), description)),
        Some((
            b",\"parameters\":".as_slice(),
            input.tertiary.unwrap_or_default(),
        )),
    ];
    let length = fields
        .iter()
        .flatten()
        .map(|(key, value)| key.len() + value.len())
        .sum::<usize>()
        + 1;
    let mut output = Vec::with_capacity(length);
    for (key, value) in fields.into_iter().flatten() {
        output.extend_from_slice(key);
        output.extend_from_slice(value);
    }
    output.push(b'}');
    output
}

/// Runs one bounded, caller-owned Gemini request-content operation.
pub fn gemini_request_content_kernel(
    input: GeminiRequestContentKernelInput<'_>,
) -> Result<Vec<u8>, MojoError> {
    let capacity = output_capacity(&input)?;
    if input.kind != 0 {
        return Err(MojoError::InvalidInput);
    }
    match input.operation {
        GeminiRequestContentOperation::SanitizeSchema => {
            let raw = input.primary.unwrap_or_default();
            if !scan_value(raw, 0).is_some_and(<[u8]>::is_empty) {
                return Err(MojoError::InvalidInput);
            }
            let mut output = JsonOutput::new(capacity);
            let write = write_sanitized_schema(&mut output, raw, 0);
            output.finish(write)
        }
        GeminiRequestContentOperation::SanitizeFunctionSchema => {
            function_schema::sanitize(input.primary.unwrap_or_default(), capacity)
        }
        GeminiRequestContentOperation::ToolDeclaration => Ok(write_tool_declaration(input)),
        GeminiRequestContentOperation::SystemInstructionFromRequest => {
            if input.secondary.is_some() || input.tertiary.is_some() || input.quaternary.is_some() {
                return Err(MojoError::InvalidInput);
            }
            let source = input.primary.ok_or(MojoError::InvalidInput)?;
            let mut output = JsonOutput::new(capacity);
            let write = system_instruction::write_from_request(&mut output, source);
            output.finish(write)
        }
    }
}

#[cfg(test)]
mod function_tool_source_tests {
    use super::*;

    #[test]
    fn function_declaration_source_preserves_nested_field_precedence() {
        for (nested, tool_type, expected) in [
            (false, None, GeminiFunctionToolSource::None),
            (false, Some(""), GeminiFunctionToolSource::None),
            (false, Some("function"), GeminiFunctionToolSource::Flat),
            (false, Some("Function"), GeminiFunctionToolSource::None),
            (false, Some(" function"), GeminiFunctionToolSource::None),
            (
                false,
                Some("function\u{2003}"),
                GeminiFunctionToolSource::None,
            ),
            (false, Some("computer_use"), GeminiFunctionToolSource::None),
            (true, None, GeminiFunctionToolSource::Nested),
            (true, Some("function"), GeminiFunctionToolSource::Nested),
            (true, Some("text"), GeminiFunctionToolSource::Nested),
        ] {
            assert_eq!(
                gemini_function_tool_source(nested, tool_type).unwrap(),
                expected
            );
        }
    }
}

#[cfg(all(test, feature = "mojo-provider-constraints"))]
mod tests {
    use super::*;

    #[test]
    fn schema_kernel_preserves_json_boundary_and_removes_gemini_unsupported_keys() {
        let schema = br#"{"type":"object","strict":true,"properties":{"id":{"type":"string","additionalProperties":false}}}"#;
        let mut input =
            GeminiRequestContentKernelInput::new(GeminiRequestContentOperation::SanitizeSchema);
        input.primary = Some(schema);
        let output = gemini_request_content_kernel(input).unwrap();
        assert_eq!(
            output,
            br#"{"type":"object","properties":{"id":{"type":"string"}}}"#
        );
    }
}
