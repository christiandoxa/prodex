#![cfg(feature = "mojo-provider-constraints")]

use prodex_mojo_core::provider_constraints::{
    GeminiBridgeRequestKernelInput, GeminiBridgeRequestOperation, GeminiRequestContentKernelInput,
    GeminiRequestContentOperation, GeminiSignatureCandidate, gemini_bridge_request_kernel,
    gemini_request_content_kernel, gemini_signature_choice,
};

fn sanitize_function_schema(schema: &[u8]) -> Result<Vec<u8>, prodex_mojo_core::MojoError> {
    let mut input =
        GeminiRequestContentKernelInput::new(GeminiRequestContentOperation::SanitizeFunctionSchema);
    input.primary = Some(schema);
    gemini_request_content_kernel(input)
}

fn tool_config(request: &[u8]) -> Result<Vec<u8>, prodex_mojo_core::MojoError> {
    let mut input = GeminiBridgeRequestKernelInput::new(GeminiBridgeRequestOperation::ToolConfig);
    input.primary = Some(request);
    gemini_bridge_request_kernel(input)
}

fn validate_translator(request: &[u8]) -> Result<Vec<u8>, prodex_mojo_core::MojoError> {
    let mut input = GeminiBridgeRequestKernelInput::new(
        GeminiBridgeRequestOperation::ValidateTranslatorRequest,
    );
    input.primary = Some(request);
    gemini_bridge_request_kernel(input)
}

fn preserve_tool_call_signatures(messages: &[u8]) -> Result<Vec<u8>, prodex_mojo_core::MojoError> {
    let mut input = GeminiBridgeRequestKernelInput::new(
        GeminiBridgeRequestOperation::PreserveToolCallSignatures,
    );
    input.primary = Some(messages);
    gemini_bridge_request_kernel(input)
}

fn harden_tool_call_thought_signatures(
    body: &[u8],
) -> Result<Vec<u8>, prodex_mojo_core::MojoError> {
    let mut input = GeminiBridgeRequestKernelInput::new(
        GeminiBridgeRequestOperation::HardenToolCallThoughtSignatures,
    );
    input.primary = Some(body);
    gemini_bridge_request_kernel(input)
}

#[test]
fn schema_union_ignores_empty_any_of_before_one_of() {
    assert_eq!(
        sanitize_function_schema(br#"{"anyOf":[],"oneOf":[{"type":"string"}]}"#).unwrap(),
        br#"{"type":"string"}"#
    );
}

#[test]
fn schema_sanitizer_keeps_array_order_duplicates_unicode_and_filters_wrong_types() {
    assert_eq!(
        sanitize_function_schema(
            r#"{"type":"string","enum":["β","a","β"],"required":["z","x","z"]}"#.as_bytes()
        )
        .unwrap(),
        r#"{"type":"string","enum":["β","a","β"],"required":["z","x","z"]}"#.as_bytes()
    );
    assert_eq!(
        sanitize_function_schema(
            br#"{"type":false,"description":7,"format":" ","enum":[1,"x"],"properties":[],"required":[" ",false,"x"],"items":false}"#
        )
        .unwrap(),
        br#"{"type":"object","enum":["x"],"required":["x"],"items":{"type":"object"}}"#
    );
    assert_eq!(
        sanitize_function_schema(b"null").unwrap(),
        br#"{"type":"object"}"#
    );
}

#[test]
fn schema_sanitizer_handles_large_unicode_descriptions() {
    let description = "λ🙂".repeat(40_000);
    let input = format!(r#"{{"type":"string","description":"{description}"}}"#);
    let expected = input.clone();

    assert!(input.len() > 64 * 1024);
    assert_eq!(
        sanitize_function_schema(input.as_bytes()).unwrap(),
        expected.as_bytes()
    );
}

#[test]
fn function_schema_keeps_wire_order_and_fragment_capacity() {
    assert_eq!(
        sanitize_function_schema(
            br#"{"type":"STRING","\u0074ype":"number","type":["integer","null"],"description":"\u001c","format":"\u2003value","required":["","id","id"],"ignored":false}"#
        )
        .unwrap(),
        br#"{"type":"integer","nullable":true,"format":"\u2003value","required":["id","id"]}"#
    );
    let repeated = format!(r#"{{"allOf":[{}0]}}"#, "0,".repeat(999));
    assert_eq!(
        sanitize_function_schema(repeated.as_bytes()),
        Err(prodex_mojo_core::MojoError::Capacity)
    );
}

#[test]
fn tool_choice_uses_nested_name_when_valid_and_outer_name_when_nested_is_wrong_typed() {
    assert_eq!(
        tool_config(r#"{"tool_choice":{"function":{"name":7},"name":"fallback🙂"}}"#.as_bytes())
            .unwrap(),
        r#"{"functionCallingConfig":{"mode":"ANY","allowedFunctionNames":["fallback🙂"]}}"#
            .as_bytes()
    );
    assert_eq!(
        tool_config(br#"{"tool_choice":{"function":{"name":"nested"},"name":"outer"}}"#).unwrap(),
        br#"{"functionCallingConfig":{"mode":"ANY","allowedFunctionNames":["nested"]}}"#
    );
    assert_eq!(
        tool_config(br#"{"tool_choice":{"name":false}}"#).unwrap(),
        b"null"
    );
}

#[test]
fn candidate_count_validation_checks_alias_conflicts_before_exact_one() {
    let operation = GeminiBridgeRequestOperation::ValidateCandidateCount;
    let validate = |body| {
        gemini_bridge_request_kernel(GeminiBridgeRequestKernelInput {
            primary: Some(body),
            ..GeminiBridgeRequestKernelInput::new(operation)
        })
    };
    assert_eq!(
        validate(br#"{"candidateCount":1,"candidate_count":1.0}"#).unwrap(),
        br#""invalid_candidate_count: Gemini request fields `candidate_count` and `candidateCount` conflict""#
    );
    assert_eq!(
        validate(br#"{"candidate_count":2,"candidate_count":null,"candidateCount":1}"#).unwrap(),
        b"null"
    );
}

#[test]
fn generate_content_body_preserves_raw_fragments_in_both_request_styles() {
    let operation = GeminiBridgeRequestOperation::GenerateContentBody;
    let request = br#"  {"contents":[]}  "#;
    let build = |model, kind| {
        gemini_bridge_request_kernel(GeminiBridgeRequestKernelInput {
            primary: Some(model),
            secondary: Some(br#""sample-project""#),
            tertiary: Some(request),
            kind,
            ..GeminiBridgeRequestKernelInput::new(operation)
        })
    };
    assert_eq!(build(br#""gemini-3""#, 0).unwrap(), request);
    assert_eq!(
        build(br#""gemini-3""#, 1).unwrap(),
        br#"{"model":"gemini-3","project":"sample-project","request":  {"contents":[]}  }"#
    );
    assert_eq!(
        build(b"{", 0),
        Err(prodex_mojo_core::MojoError::InvalidInput)
    );
}

#[test]
fn raw_translator_keeps_tool_order_schema_sanitization_and_metadata_aliases() {
    let operation = GeminiBridgeRequestOperation::RawTranslatorRequest;
    let input = GeminiBridgeRequestKernelInput {
        primary: Some(br#"{
            "tools":[{"type":"url_context"},{"type":"code_interpreter"},{"function":{"name":"sample","parameters":{"strict":true,"type":"object"}}}],
            "response_format":{"type":"json_schema","schema":{"$schema":"ignored","title":"keep"}},
            "text":{"format":{"type":"json_object"}},
            "safetySettings":[{"category":"ignored"}],
            "safety_settings":null,
            "cachedContent":"ignored",
            "cached_content":null,
            "labels":{"suite":"sample"}
        }"#),
        tertiary: Some(b"[]"),
        senary: Some(br#""gemini-2.5""#),
        ..GeminiBridgeRequestKernelInput::new(operation)
    };
    assert_eq!(
        gemini_bridge_request_kernel(input).unwrap(),
        br#"{"model":"gemini-2.5","request":{"contents":[],"generationConfig":{"responseMimeType":"application/json","responseJsonSchema":{"title":"keep"},"thinkingConfig":{"includeThoughts":true,"thinkingBudget":8192}},"tools":[{"codeExecution":{}},{"urlContext":{}},{"functionDeclarations":[{"name":"sample","description":"","parameters":{"type":"object"}}]}],"safetySettings":null,"labels":{"suite":"sample"}}}"#
    );
}

#[test]
fn generation_config_preserves_duplicate_format_fields_and_effort_presence() {
    let operation = GeminiBridgeRequestOperation::GenerationConfig;
    let config = |original, model, budget| {
        gemini_bridge_request_kernel(GeminiBridgeRequestKernelInput {
            primary: Some(original),
            secondary: Some(b"{}"),
            tertiary: Some(model),
            quaternary: budget,
            ..GeminiBridgeRequestKernelInput::new(operation)
        })
    };
    let original = br#"{"responseMimeType":"text/plain","text":{"format":{"type":"json_schema","schema":null,"json_schema":{"ignored":true}}},"reasoning":{"effort":""}}"#;
    assert_eq!(
        config(original, br#""GEMINI-4-ARGON""#, Some(b"{")).unwrap(),
        br#"{"responseMimeType":"text/plain","responseMimeType":"application/json","responseJsonSchema":null,"thinkingConfig":{"includeThoughts":true,"thinkingLevel":"HIGH"}}"#
    );
    assert_eq!(
        config(b"{}", br#""gemini-4-argon""#, None).unwrap(),
        br#"{"thinkingConfig":{"includeThoughts":true,"thinkingLevel":"MEDIUM"}}"#
    );
    assert_eq!(
        config(b"{}", br#""gemini-4-argon" "#, None).unwrap(),
        br#"{"thinkingConfig":{"includeThoughts":true,"thinkingBudget":8192}}"#
    );
}

#[test]
fn simple_gemini_requests_preserve_tool_choice_and_argument_fragment_rules() {
    let operation = GeminiBridgeRequestOperation::SimpleRequest;
    let is_simple = |body| {
        gemini_bridge_request_kernel(GeminiBridgeRequestKernelInput {
            primary: Some(body),
            ..GeminiBridgeRequestKernelInput::new(operation)
        })
        .unwrap()
    };
    assert_eq!(
        is_simple(br#"{"input":"text","tool_choice":"required"}"#),
        b"true"
    );
    assert_eq!(
        is_simple(br#"{"input":"text","tools":[],"tool_choice":"required"}"#),
        b"false"
    );
    assert_eq!(
        is_simple(
            br#"{"input":[{"role":"assistant","tool_calls":[{"function":{"name":"sample","arguments":"{\"argument\":\u0022value\u0022}"}}]}]}"#
        ),
        b"true"
    );
    assert_eq!(
        is_simple(
            br#"{"input":[{"role":"assistant","tool_calls":[{"function":{"name":"sample","arguments":"\uD800"}}]}]}"#
        ),
        b"false"
    );
}

#[test]
fn tool_declaration_keeps_the_existing_json_shape() {
    let mut input =
        GeminiRequestContentKernelInput::new(GeminiRequestContentOperation::ToolDeclaration);
    input.primary = Some(br#""lookup""#);
    input.secondary = Some(br#""Look up a record""#);
    input.tertiary = Some(br#"{"type":"object"}"#);

    assert_eq!(
        gemini_request_content_kernel(input).unwrap(),
        br#"{"name":"lookup","description":"Look up a record","parameters":{"type":"object"}}"#
    );
    input.secondary = None;
    assert_eq!(
        gemini_request_content_kernel(input).unwrap(),
        br#"{"name":"lookup","parameters":{"type":"object"}}"#
    );
}

#[test]
fn project_rewrite_keeps_the_native_field_scope_and_original_bad_fragment() {
    let operation = GeminiBridgeRequestOperation::NativeProject;
    let rewrite = |primary, secondary| {
        gemini_bridge_request_kernel(GeminiBridgeRequestKernelInput {
            primary: Some(primary),
            secondary: Some(secondary),
            ..GeminiBridgeRequestKernelInput::new(operation)
        })
    };
    let request = br#" { "project":"old","pro\u006aect":"escaped","metadata":{"duetProject":"old","project":"keep"},"request":{"projectId":"old","items":[{"project":"keep"}]}} "#;
    assert_eq!(
        rewrite(request, br#""selected""#).unwrap(),
        br#"{"project":"selected","pro\u006aect":"escaped","metadata":{"duetProject":"selected","project":"keep"},"request":{"projectId":"selected","items":[{"project":"keep"}]}}"#
    );
    assert_eq!(rewrite(request, b"{").unwrap(), request);
}

#[test]
fn tool_removal_preserves_nested_scope_duplicate_members_and_retained_bytes() {
    let operation = GeminiBridgeRequestOperation::RequestBodyWithoutTool;
    let rewrite = |body| {
        gemini_bridge_request_kernel(GeminiBridgeRequestKernelInput {
            primary: Some(body),
            secondary: Some(b"computerUse"),
            ..GeminiBridgeRequestKernelInput::new(operation)
        })
    };
    assert_eq!(
        rewrite(
            br#"{"tools":[{"computerUse":{}}],"request":{"tools":[{"computerUse":{}},{ "keep" : true }]},"request":{"tools":[{"computerUse":{}}],"other":1}}"#
        )
        .unwrap(),
        br#"{"tools":[{"computerUse":{}}],"request":{"tools":[{ "keep" : true }]},"request":{"other":1}}"#
    );
    assert_eq!(
        rewrite(br#"{"request":null,"request":{"tools":[]}}"#),
        Err(prodex_mojo_core::MojoError::InvalidInput),
    );
}

#[test]
fn translator_validation_checks_local_media_before_candidate_count_and_tools() {
    let result = validate_translator(
        br#"{"candidateCount":7,"tools":false,"input":[{"type":"input_audio","filePath":null}]}"#,
    )
    .unwrap();
    assert_eq!(
        result,
        br#"{"tag":1,"index":-1,"detail":null,"reason":null}"#
    );
}

#[test]
fn translator_validation_keeps_malformed_and_null_tool_precedence() {
    let cases = [
        (
            br#"{"tools":null}"#.as_slice(),
            "invalid_tool_declaration: Gemini request field `tools` must be an array",
        ),
        (
            br#"{"tools":[null]}"#.as_slice(),
            "invalid_tool_declaration: Gemini request field `tools[0]` must be an object",
        ),
        (
            br#"{"tools":[{"type":"function","function":{"name":"lookup"}}]}"#.as_slice(),
            "invalid_tool_declaration: Gemini request field `tools[0].function.parameters` is required",
        ),
    ];
    for (request, reason) in cases {
        let output = String::from_utf8(validate_translator(request).unwrap()).unwrap();
        assert!(output.contains(reason), "output={output}");
    }
}

#[test]
fn translator_validation_accepts_flat_function_and_preserves_unsupported_tool_tag() {
    let flat = String::from_utf8(
        validate_translator(br#"{"tools":[{"type":"function","name":"lookup","parameters":{}}]}"#)
            .unwrap(),
    )
    .unwrap();
    assert!(flat.contains(r#""tag":0"#), "output={flat}");

    let unsupported = String::from_utf8(
        validate_translator(br#"{"tools":[{"type":"custom","name":"lookup"}]}"#).unwrap(),
    )
    .unwrap();
    assert!(unsupported.contains(r#""tag":16"#), "output={unsupported}");
    assert!(
        unsupported.contains(r#""reason":null"#),
        "output={unsupported}"
    );
}

#[test]
fn translator_validation_nested_path_mode_wraps_flat_function_errors() {
    let mut input = GeminiBridgeRequestKernelInput::new(
        GeminiBridgeRequestOperation::ValidateTranslatorRequest,
    );
    input.primary = Some(
        br#"{"tools":[{"type":"function","name":"lookup","parameters":{}},{"type":"function","name":"missing_schema"}]}"#,
    );
    input.kind = 1;

    let output = String::from_utf8(gemini_bridge_request_kernel(input).unwrap()).unwrap();

    assert!(
        output.contains(
            "invalid_tool_declaration: Gemini request field `tools[1].function.parameters` is required"
        ),
        "output={output}"
    );
}

#[test]
fn translator_validation_rejects_oversized_json_before_mojo_execution() {
    let oversized = vec![b' '; 4 * 1024 * 1024 + 1];
    assert_eq!(
        validate_translator(&oversized),
        Err(prodex_mojo_core::MojoError::InvalidInput)
    );
}

#[test]
fn signature_choice_keeps_invalid_presence_from_falling_through() {
    let candidates = [
        GeminiSignatureCandidate {
            present: true,
            text: None,
        },
        GeminiSignatureCandidate {
            present: true,
            text: Some("fallback"),
        },
        GeminiSignatureCandidate {
            present: false,
            text: None,
        },
        GeminiSignatureCandidate {
            present: false,
            text: None,
        },
        GeminiSignatureCandidate {
            present: false,
            text: None,
        },
        GeminiSignatureCandidate {
            present: false,
            text: None,
        },
        GeminiSignatureCandidate {
            present: false,
            text: None,
        },
    ];
    assert_eq!(gemini_signature_choice(&candidates).unwrap(), None);

    let candidates = [
        GeminiSignatureCandidate {
            present: false,
            text: None,
        },
        GeminiSignatureCandidate {
            present: true,
            text: Some("\u{2003}雪\u{3000}"),
        },
        GeminiSignatureCandidate {
            present: false,
            text: None,
        },
        GeminiSignatureCandidate {
            present: false,
            text: None,
        },
        GeminiSignatureCandidate {
            present: false,
            text: None,
        },
        GeminiSignatureCandidate {
            present: false,
            text: None,
        },
        GeminiSignatureCandidate {
            present: false,
            text: None,
        },
    ];
    assert_eq!(gemini_signature_choice(&candidates).unwrap(), Some(1));
}

#[test]
fn signature_preservation_rewrites_tool_calls() {
    let input = br#"[{"role":"assistant","tool_calls":[{"extra_content":{"google":{"thought_signature":"sig-a"}},"gemini_thought_signature":"ignored","function":{"name":"shell"}}]},{"tool_calls":[{"gemini_thought_signature":"  ","thought_signature":"fallback"}]},{"tool_calls":[{"function":{"thoughtSignature":"\u2003sig-b\u3000"}}]},{"tool_calls":[{"gemini_thought_signature":42,"thought_signature":"blocked"}]},{"role":"user","content":"unchanged"}]"#;

    assert_eq!(
        preserve_tool_call_signatures(input).unwrap(),
        br#"[{"role":"assistant","tool_calls":[{"extra_content":{"google":{"thought_signature":"sig-a"}},"function":{"name":"shell"}}]},{"tool_calls":[{"gemini_thought_signature":"  ","thought_signature":"fallback"}]},{"tool_calls":[{"function":{"thoughtSignature":"\u2003sig-b\u3000"},"extra_content":{"google":{"thought_signature":"\u2003sig-b\u3000"}}}]},{"tool_calls":[{"gemini_thought_signature":42,"thought_signature":"blocked"}]},{"role":"user","content":"unchanged"}]"#
    );
}

#[test]
fn signature_preservation_blocks_invalid_aliases_and_updates_each_extra_content() {
    let input = br#" [ { "tool_calls" : [{"extra_content":{"google":{"thought_signature":"\u001c"}},"thoughtSignature":"blocked"},{ "extra_content":{"other":1},"function":{"thoughtSignature":" sample\u03bc "},"extra_content":null }] } ] "#;
    let output = preserve_tool_call_signatures(input).unwrap();
    assert_eq!(
        output,
        br#"[{"tool_calls":[{"extra_content":{"google":{"thought_signature":"\u001c"}},"thoughtSignature":"blocked"},{"extra_content":{"google":{"thought_signature":" sample\u03bc "}},"function":{"thoughtSignature":" sample\u03bc "},"extra_content":{"google":{"thought_signature":" sample\u03bc "}}}]}]"#
    );
}

#[test]
fn signature_preservation_accepts_empty_messages_and_rejects_non_array_json() {
    assert_eq!(preserve_tool_call_signatures(b"[]").unwrap(), b"[]");
    assert_eq!(
        preserve_tool_call_signatures(br#"[{"tool_calls":[]}]"#).unwrap(),
        br#"[{"tool_calls":[]}]"#
    );
    assert_eq!(
        preserve_tool_call_signatures(br#"{}"#),
        Err(prodex_mojo_core::MojoError::InvalidInput)
    );
}

#[test]
fn thought_signature_hardening_returns_body_and_injection_count_envelope() {
    let output = harden_tool_call_thought_signatures(
        br#"{"request":{"contents":[{"role":"model","parts":[{"functionCall":{"name":"first"}},{"functionCall":{"name":"second"}}]}]}}"#,
    )
    .unwrap();
    let output = String::from_utf8(output).unwrap();
    assert!(output.ends_with(",1]"), "output={output}");
    assert!(
        output.contains("\"thoughtSignature\":\"skip_thought_signature_validator\""),
        "output={output}"
    );
    assert_eq!(output.matches("\"thoughtSignature\"").count(), 1);
}

#[test]
fn thought_signature_hardening_keeps_valid_scalar_json_as_a_noop() {
    let output = harden_tool_call_thought_signatures(b"null").unwrap();
    assert_eq!(output, br#"[null,0]"#);
}

#[test]
fn thought_signature_hardening_uses_the_wrapped_scope_and_first_function_call() {
    let output = harden_tool_call_thought_signatures(
        br#"{"contents":[{"role":"model","parts":[{"functionCall":{}}]}],"request":{"contents":[{"role":"model","parts":[{"functionCall":null,"thoughtSignature":"\u001c","thought_signature":"blocked"},{"functionCall":{}}]}]}}"#,
    )
    .unwrap();
    assert_eq!(
        output,
        br#"[{"contents":[{"role":"model","parts":[{"functionCall":{}}]}],"request":{"contents":[{"role":"model","parts":[{"functionCall":null,"thoughtSignature":"\u001c","thought_signature":"blocked","thoughtSignature":"skip_thought_signature_validator"},{"functionCall":{}}]}]}},1]"#
    );
}

#[test]
fn system_instruction_from_request_joins_system_and_contextual_user_text() {
    let mut input = GeminiRequestContentKernelInput::new(
        GeminiRequestContentOperation::SystemInstructionFromRequest,
    );
    input.primary = Some(
        br#"{"input":[
            {"role":"system","content":"system one"},
            {"role":"user","content":"  <environment_context>synthetic</environment_context>"},
            {"role":"system","content":[{"text":"system two"},{"content":"system three"}]},
            {"role":"user","content":"actual request"}
        ]}"#,
    );

    assert_eq!(
        gemini_request_content_kernel(input).unwrap(),
        br#"{"parts":[{"text":"system one\n\nsystem two\nsystem three\n\n  <environment_context>synthetic</environment_context>"}]}"#
    );
}

#[test]
fn text_contents_groups_tool_responses_and_uses_the_latest_call_declaration() {
    let operation = GeminiBridgeRequestOperation::TextContents;
    let input = GeminiBridgeRequestKernelInput {
        primary: Some(br#"{"input":[
            {"role":"assistant","tool_calls":[{"id":"call-a","function":{"name":"sample","arguments":"true"}}]},
            {"role":"tool","tool_call_id":"call-a","content":"plain text"},
            {"role":"assistant","tool_calls":[{"id":"call-a","function":null}]},
            {"role":"tool","tool_call_id":"call-a","content":"null"},
            {"role":"tool","tool_call_id":"call-a","name":"","content":"{\"status\":\"ok\"}"}
        ]}"#),
        ..GeminiBridgeRequestKernelInput::new(operation)
    };
    assert_eq!(
        gemini_bridge_request_kernel(input).unwrap(),
        br#"{"systemInstruction":null,"contents":[{"role":"model","parts":[{"functionCall":{"name":"sample","args":true,"id":"call-a"}}]},{"role":"user","parts":[{"functionResponse":{"name":"sample","response":{"output":"plain text"},"id":"call-a"}}]},{"role":"model","parts":[{"functionCall":{"name":"tool_call","args":{},"id":"call-a"}}]},{"role":"user","parts":[{"functionResponse":{"name":"tool_call","response":null,"id":"call-a"}},{"functionResponse":{"name":"","response":{"status":"ok"},"id":"call-a"}}]}]}"#
    );
}

#[test]
fn text_contents_preserves_escaped_uri_regions_and_media_fallbacks() {
    let operation = GeminiBridgeRequestOperation::TextContents;
    let input = GeminiBridgeRequestKernelInput {
        primary: Some(br#"{"input":[{"role":"user","content":[
            {"type":"input_text","text":"describe media"},
            {"type":"input_image","image_url":{"url":"\u001c https:\/\/example.com/file.\u0050NG\u003fq=1\u3000"}},
            {"type":"input_file","data":"data:\u0020;BASE64,YQ==","fileUrl":"https://example.com/ignored"},
            {"type":"input_file","data":"\u001c","fileUri":"https://example.com/sample.MOV#tail","mime_type":null,"mimeType":"ignored"}
        ]}]}"#),
        ..GeminiBridgeRequestKernelInput::new(operation)
    };
    assert_eq!(
        gemini_bridge_request_kernel(input).unwrap(),
        br#"{"systemInstruction":null,"contents":[{"role":"user","parts":[{"text":"describe media"},{"fileData":{"fileUri":"https:\/\/example.com/file.\u0050NG\u003fq=1","mimeType":"image/png"}},{"inlineData":{"mimeType":"application/octet-stream","data":"YQ=="}},{"fileData":{"fileUri":"https://example.com/sample.MOV#tail","mimeType":"video/quicktime"}}]}]}"#
    );
}

#[test]
fn system_instruction_retains_empty_parts_and_contextual_escape_spelling() {
    let operation = GeminiRequestContentOperation::SystemInstructionFromRequest;
    let input = GeminiRequestContentKernelInput {
        primary: Some(br#"{"input":[
            {"role":"user","content":"ordinary\n\n<skills_instructions>ignored"},
            {"role":"system","content":[{"text":""},{"text":null,"content":"blocked"},{"content":"system text"}]},
            {"role":"user","content":[{"text":"\u001c\u003cenvironment_context>sample"},{"text":"<skills_instructions>sample"}]},
            {"role":null,"content":false,"text":"<model_switch>sample"}
        ]}"#),
        ..GeminiRequestContentKernelInput::new(operation)
    };
    assert_eq!(
        gemini_request_content_kernel(input).unwrap(),
        br#"{"parts":[{"text":"\nsystem text\n\n\u001c\u003cenvironment_context>sample\n<skills_instructions>sample\n\n<model_switch>sample"}]}"#
    );
}

#[test]
fn system_instruction_from_request_handles_empty_wrong_shapes_and_invalid_json() {
    for request in [
        br#"{"input":[{"role":"system","content":" \t"},{"role":"user","content":" \n\n "}]}"#
            .as_slice(),
        br#"{"input":"not-an-array"}"#.as_slice(),
    ] {
        let mut input = GeminiRequestContentKernelInput::new(
            GeminiRequestContentOperation::SystemInstructionFromRequest,
        );
        input.primary = Some(request);
        assert_eq!(gemini_request_content_kernel(input).unwrap(), b"null");
    }

    let mut input = GeminiRequestContentKernelInput::new(
        GeminiRequestContentOperation::SystemInstructionFromRequest,
    );
    input.primary = Some(b"{");
    assert_eq!(
        gemini_request_content_kernel(input),
        Err(prodex_mojo_core::MojoError::InvalidInput)
    );
}
