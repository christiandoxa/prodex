use crate::KernelError;

mod assembly;
mod builtin_tools;
mod generation_config;
mod request_options;
mod rewrites;
mod simple_request;
mod text_contents;
mod thought_signatures;
mod validation;
pub use builtin_tools::gemini_builtin_tool_positions;

const GEMINI_BRIDGE_REQUEST_MAX_BYTES: usize = 4 * 1024 * 1024;
const GEMINI_SIGNATURE_PRESERVATION_MAX_BYTES: usize = 16 * 1024 * 1024;

/// Deterministic operations used to assemble and validate Gemini requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum GeminiBridgeRequestOperation {
    GenerateContentRequest = 1,
    GenerateContentBody = 2,
    GenerationConfig = 3,
    NativeProject = 4,
    RequestBodyWithoutTool = 5,
    SimpleRequest = 6,
    ValidateCandidateCount = 7,
    ToolConfig = 8,
    TextContents = 9,
    RawTranslatorRequest = 10,
    ValidateTranslatorRequest = 11,
    PreserveToolCallSignatures = 12,
    HardenToolCallThoughtSignatures = 13,
    ValidateToolArray = 14,
}

/// Borrowed JSON fragments for one bounded Gemini bridge request operation.
#[derive(Debug, Clone, Copy)]
pub struct GeminiBridgeRequestKernelInput<'a> {
    pub operation: GeminiBridgeRequestOperation,
    pub primary: Option<&'a [u8]>,
    pub secondary: Option<&'a [u8]>,
    pub tertiary: Option<&'a [u8]>,
    pub quaternary: Option<&'a [u8]>,
    pub quinary: Option<&'a [u8]>,
    pub senary: Option<&'a [u8]>,
    pub septenary: Option<&'a [u8]>,
    pub octonary: Option<&'a [u8]>,
    pub kind: i64,
}

impl<'a> GeminiBridgeRequestKernelInput<'a> {
    pub const fn new(operation: GeminiBridgeRequestOperation) -> Self {
        Self {
            operation,
            primary: None,
            secondary: None,
            tertiary: None,
            quaternary: None,
            quinary: None,
            senary: None,
            septenary: None,
            octonary: None,
            kind: 0,
        }
    }
}

fn output_capacity(input: &GeminiBridgeRequestKernelInput<'_>) -> Result<usize, KernelError> {
    let max_bytes = if matches!(
        input.operation,
        GeminiBridgeRequestOperation::PreserveToolCallSignatures
            | GeminiBridgeRequestOperation::HardenToolCallThoughtSignatures
    ) {
        GEMINI_SIGNATURE_PRESERVATION_MAX_BYTES
    } else {
        GEMINI_BRIDGE_REQUEST_MAX_BYTES
    };
    [
        input.primary,
        input.secondary,
        input.tertiary,
        input.quaternary,
        input.quinary,
        input.senary,
        input.septenary,
        input.octonary,
    ]
    .into_iter()
    .flatten()
    .try_fold(0_usize, |total, value| {
        if value.len() > max_bytes {
            return Err(KernelError::InvalidInput);
        }
        total
            .checked_add(value.len())
            .ok_or(KernelError::InvalidInput)
    })
    .and_then(|total| {
        total
            .checked_mul(4)
            .and_then(|value| value.checked_add(4096))
            .ok_or(KernelError::InvalidInput)
    })
}

/// Runs one bounded, caller-owned Gemini bridge request operation.
pub fn gemini_bridge_request_kernel(
    input: GeminiBridgeRequestKernelInput<'_>,
) -> Result<Vec<u8>, KernelError> {
    use GeminiBridgeRequestOperation as Operation;

    let capacity = output_capacity(&input)?;
    match input.operation {
        Operation::GenerateContentRequest => assembly::generate_content(input, capacity),
        Operation::GenerateContentBody => rewrites::generate_content_body(input, capacity),
        Operation::GenerationConfig => generation_config::generation_config(input, capacity),
        Operation::NativeProject => rewrites::native_project(input, capacity),
        Operation::RequestBodyWithoutTool => rewrites::without_tool(input, capacity),
        Operation::SimpleRequest => simple_request::simple_request(input),
        Operation::ValidateCandidateCount => request_options::validate_candidate_count(input),
        Operation::ToolConfig => request_options::tool_config(input, capacity),
        Operation::TextContents => text_contents::text_contents(input, capacity),
        Operation::RawTranslatorRequest => assembly::raw_translator(input, capacity),
        Operation::ValidateTranslatorRequest | Operation::ValidateToolArray => {
            validation::validate(input, capacity)
        }
        Operation::HardenToolCallThoughtSignatures => thought_signatures::harden(input, capacity),
        Operation::PreserveToolCallSignatures => thought_signatures::preserve(input, capacity),
    }
}

#[cfg(test)]
mod gemini_builtin_batch_tests {
    use super::*;

    #[test]
    fn compiled_gemini_tool_array_validator_preserves_first_error_index_and_local_media() {
        let request = br#"{"tools":[
            {"type":"web_search"},
            {"type":"function","function":{"name":"","parameters":{}}},
            {"type":"function","function":{"name":"valid","parameters":{}}}
        ]}"#;
        let plan = gemini_bridge_request_kernel(GeminiBridgeRequestKernelInput {
            operation: GeminiBridgeRequestOperation::ValidateToolArray,
            primary: Some(request),
            ..GeminiBridgeRequestKernelInput::new(GeminiBridgeRequestOperation::ValidateToolArray)
        })
        .unwrap();
        let text = std::str::from_utf8(&plan).unwrap();
        assert!(text.contains(r#""index":1"#), "{text}");
        assert!(text.contains(r#"tools[1].function.name"#), "{text}");

        let mixed_media = br#"{"tools":[
            {"type":"function","function":null,
             "attachment":{"type":"image_url","file_path":"/tmp/example.png"}},
            {"type":"function","function":{"name":"fine","parameters":{}}}
        ]}"#;
        let valid = gemini_bridge_request_kernel(GeminiBridgeRequestKernelInput {
            operation: GeminiBridgeRequestOperation::ValidateToolArray,
            primary: Some(mixed_media),
            ..GeminiBridgeRequestKernelInput::new(GeminiBridgeRequestOperation::ValidateToolArray)
        })
        .unwrap();
        assert!(std::str::from_utf8(&valid).unwrap().contains(r#""tag":0"#));
        assert_eq!(
            gemini_bridge_request_kernel(GeminiBridgeRequestKernelInput {
                operation: GeminiBridgeRequestOperation::ValidateToolArray,
                primary: Some(request),
                kind: 2,
                ..GeminiBridgeRequestKernelInput::new(
                    GeminiBridgeRequestOperation::ValidateToolArray
                )
            }),
            Err(KernelError::InvalidInput),
        );
    }

    #[test]
    fn compiled_gemini_tool_array_validator_skips_only_verified_bridge_positions() {
        let request = br#"{"tools":[
            {"type":"tool_search","parameters":{"type":"object"}},
            {"type":"function","function":{"name":"","parameters":{}}},
            {"type":"web_search"}
        ]}"#;
        let operation = GeminiBridgeRequestOperation::ValidateToolArray;
        let plan = |verified: Option<&[u8]>| {
            gemini_bridge_request_kernel(GeminiBridgeRequestKernelInput {
                operation,
                primary: Some(request),
                secondary: verified,
                ..GeminiBridgeRequestKernelInput::new(operation)
            })
        };
        let initial = String::from_utf8(plan(None).unwrap()).unwrap();
        assert!(initial.contains(r#""tag":16"#), "{initial}");
        assert!(initial.contains(r#""index":0"#), "{initial}");

        let after_bridge = String::from_utf8(plan(Some(br#""100""#)).unwrap()).unwrap();
        assert!(after_bridge.contains(r#""index":1"#), "{after_bridge}");
        assert!(
            after_bridge.contains("tools[1].function.name"),
            "{after_bridge}"
        );

        let skipped_all = String::from_utf8(plan(Some(br#""110""#)).unwrap()).unwrap();
        assert!(skipped_all.contains(r#""tag":0"#), "{skipped_all}");
        for malformed in [
            br#""10""#.as_slice(),
            br#""1000""#.as_slice(),
            br#""10X""#.as_slice(),
            b"true".as_slice(),
        ] {
            assert_eq!(plan(Some(malformed)), Err(KernelError::InvalidInput));
        }
    }

    #[test]
    fn gemini_builtin_batch_recognizes_aliases_and_sanitized_tool_set() {
        let body = br#"{"tools":[
            {"type":"web_search"},
            {"type":"function","function":{"name":"lookup"}},
            {"type":"computerUse","function":{"name":"ignored"}},
            {"type":"url_context"},
            {"type":"my_unknown_tool"},
            {"type":"web_search_preview_2099"},
            {"computerUse":{}},
            {"type":"web_fetch_preview_new"},
            {"type":"function","name":"x"},
            {"type":"code_interpreter"},
            {"type":"codeExecution"}
        ]}"#;
        assert_eq!(
            gemini_builtin_tool_positions(body, 11),
            Ok(vec![0, 2, 3, 5, 6, 7, 9, 10]),
        );
        assert_eq!(
            gemini_builtin_tool_positions(br#"{"tools":[]}"#, 0),
            Ok(vec![]),
        );
        assert_eq!(
            gemini_builtin_tool_positions(body, 10),
            Err(KernelError::Capacity),
        );
        assert_eq!(
            gemini_builtin_tool_positions(body, 12),
            Err(KernelError::InvalidOutput),
        );
        assert_eq!(
            gemini_builtin_tool_positions(
                br#"{"tools":[{"type":"function"},{"type":"function"}]}"#,
                2
            ),
            Ok(vec![]),
        );
    }
}
