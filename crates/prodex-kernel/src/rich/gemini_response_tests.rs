use super::*;
use crate::KernelIssue;

fn completed_tool_call_input<'a>(
    call_id: &'a str,
    name: &'a str,
    arguments: &'a str,
) -> GeminiResponseKernelInput<'a> {
    let mut input =
        GeminiResponseKernelInput::new(GeminiResponseKernelOperation::StreamCompletedToolCallItem);
    input.call_id = Some(call_id);
    input.name = Some(name);
    input.arguments = Some(arguments);
    input
}

#[test]
fn stream_completed_tool_call_item_preserves_exact_bytes_for_each_branch() {
    let mut ordinary = completed_tool_call_input("call_1", "plain_tool", r#"{"text":"雪"}"#);
    ordinary.signature = Some("signature-🌱");
    let expected_ordinary = r#"{"type":"function_call","call_id":"call_1","name":"plain_tool","arguments":"{\"text\":\"雪\"}","gemini_thought_signature":"signature-🌱"}"#;
    assert_eq!(
        gemini_response_kernel(ordinary).unwrap(),
        expected_ordinary.as_bytes(),
    );

    let mut tool_search =
        completed_tool_call_input("call_search", "tool_search", r#"{"query":"sqz tools"}"#);
    tool_search.created_at_present = true;
    assert_eq!(
        gemini_response_kernel(tool_search).unwrap(),
        br#"{"type":"tool_search_call","call_id":"call_search","execution":"client","arguments":{"query":"sqz tools"}}"#,
    );

    let mut malformed_search = completed_tool_call_input("call_raw", "tool_search", "not-json");
    malformed_search.signature = Some("sig");
    assert_eq!(
        gemini_response_kernel(malformed_search).unwrap(),
        br#"{"type":"function_call","call_id":"call_raw","name":"tool_search","arguments":"not-json","gemini_thought_signature":"sig"}"#,
    );

    let mut apply_patch = completed_tool_call_input("call_patch", "apply_patch", "{}");
    apply_patch.created_at_present = true;
    apply_patch.response = Some("*** Begin Patch\n*** End Patch");
    assert_eq!(
        gemini_response_kernel(apply_patch).unwrap(),
        br#"{"type":"custom_tool_call","call_id":"call_patch","name":"apply_patch","input":"*** Begin Patch\n*** End Patch"}"#,
    );

    let mut blocked = completed_tool_call_input("call_blocked", "tool_search", r#"{"query":"x"}"#);
    blocked.created_at_present = true;
    blocked.reason_present = true;
    blocked.message = Some("blocked \"quote\"\n");
    assert_eq!(
        gemini_response_kernel(blocked).unwrap(),
        br#"{"type":"message","role":"assistant","content":[{"type":"output_text","text":"blocked \"quote\"\n"}]}"#,
    );
}

#[test]
fn buffered_response_uses_part_presence_for_text_precedence() {
    let call = r#"[{"type":"function_call","call_id":"call_1","name":"tool","arguments":"{}"}]"#;
    let mut suppressed =
        GeminiResponseKernelInput::new(GeminiResponseKernelOperation::BufferedResponse);
    suppressed.response_id = Some("resp_1");
    suppressed.model = Some("gemini-test");
    suppressed.response = Some("01");
    suppressed.reason_present = true;
    suppressed.delta = Some("hidden text");
    suppressed.output = Some(call);
    assert_eq!(
        gemini_buffered_response_kernel(suppressed).unwrap(),
        br#"{"id":"resp_1","object":"response","model":"gemini-test","output":[{"type":"function_call","call_id":"call_1","name":"tool","arguments":"{}"}]}"#,
    );

    let mut no_calls =
        GeminiResponseKernelInput::new(GeminiResponseKernelOperation::BufferedResponse);
    no_calls.response_id = Some("resp_1");
    no_calls.model = Some("gemini-test");
    no_calls.response = Some("0");
    no_calls.reason_present = true;
    no_calls.delta = Some("visible text");
    no_calls.output = Some("[]");
    assert_eq!(
        gemini_buffered_response_kernel(no_calls).unwrap(),
        br#"{"id":"resp_1","object":"response","model":"gemini-test","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"visible text"}]}]}"#,
    );

    let mut malformed_flags =
        GeminiResponseKernelInput::new(GeminiResponseKernelOperation::BufferedResponse);
    malformed_flags.response = Some("0x");
    assert!(matches!(
        gemini_buffered_response_kernel(malformed_flags),
        Err(GeminiBufferedResponseError::Kernel(_))
    ));
}

#[test]
fn response_status_keeps_prompt_feedback_escaping_and_structured_errors() {
    let mut input =
        GeminiResponseKernelInput::new(GeminiResponseKernelOperation::PromptFeedbackFailure);
    input.reason = Some("line\n\t\u{1f}\"\\ 雪");
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        r#"["gemini_prompt_blocked","Gemini blocked the prompt: line\n\t\u001f\"\\ 雪"]"#
            .as_bytes(),
    );

    input.total_token_count_present = 2;
    assert_eq!(
        gemini_response_kernel(input),
        Err(KernelError::Structured(KernelIssue {
            domain: 7,
            kind: 1,
            field: 0,
            object_index: -1,
            byte_offset: 0,
            byte_length: 1,
            expected: 0,
        }))
    );
}

#[test]
fn raw_finish_reason_selects_first_candidate_and_preserves_original_token() {
    let mut input = GeminiResponseKernelInput::new(GeminiResponseKernelOperation::RawFinishReason);
    input.response = Some(
        r#" {"candidates":[{"finishReason":"ignored"}],"candidates":[{"finishReason":"old","finishReason":"STOP\u0021"},{"finishReason":"second"}]} "#,
    );
    assert_eq!(gemini_response_kernel(input).unwrap(), br#""STOP\u0021""#);

    input.response =
        Some(r#"{"candidates":[{"finishReason":"\u3000\n\q"},{"finishReason":"ignored"}]}"#);
    assert_eq!(gemini_response_kernel(input).unwrap(), b"null");

    input.response = Some(r#"{"candidates":[{"finishReason":"STOP\q"}]}"#);
    assert_eq!(gemini_response_kernel(input).unwrap(), br#""STOP\q""#);
}

#[test]
fn large_raw_finish_reason_keeps_its_fixed_output_limit() {
    let mut input = GeminiResponseKernelInput::new(GeminiResponseKernelOperation::RawFinishReason);
    let padding = "x".repeat(GEMINI_KERNEL_MAX_BYTES);
    input.content = Some(&padding);
    let exact = format!(
        r#"{{"candidates":[{{"finishReason":"{}"}}]}}"#,
        "y".repeat(4094)
    );
    input.response = Some(&exact);
    assert_eq!(gemini_response_kernel(input).unwrap().len(), 4096);

    let over = format!(
        r#"{{"candidates":[{{"finishReason":"{}"}}]}}"#,
        "y".repeat(4095)
    );
    input.response = Some(&over);
    assert_eq!(gemini_response_kernel(input), Err(KernelError::Capacity));
}

#[test]
fn chunk_metadata_preserves_optional_aliases_and_raw_field_order() {
    let mut input =
        GeminiResponseKernelInput::new(GeminiResponseKernelOperation::StreamChunkMetadata);
    input.response_id = Some("resp_gemini_local");
    input.response = Some(
        r#" {"responseId":null,"id":"later","modelVersion":"","model":"later","usageMetadata":false,"promptFeedback":null,"candidates":[{"finishReason":"\u3000","finishMessage":"detail","safetyRatings":[]},{"finishReason":"STOP"}]} "#,
    );
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#"{"response_id":null,"model":"","usage":{"input_tokens":0,"input_tokens_details":{"cached_tokens":0,"tool_tokens":0},"output_tokens":0,"output_tokens_details":{"reasoning_tokens":0},"total_tokens":0},"response_metadata":{"gemini":{"usageMetadata":false,"finishReason":"\u3000","finishMessage":"detail","safetyRatings":[]}},"finish_reason":null}"#,
    );
}

#[test]
fn raw_usage_keeps_last_counter_and_saturates_legacy_unsigned_tokens() {
    let mut input = GeminiResponseKernelInput::new(GeminiResponseKernelOperation::RawResponseUsage);
    input.response = Some(
        r#" {"promptTokenCount":1,"promptTokenCount":18446744073709551615,"candidatesTokenCount":02,"totalTokenCount":18446744073709551616,"toolUsePromptTokenCount":7,}"#,
    );
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#"{"input_tokens":18446744073709551615,"input_tokens_details":{"cached_tokens":0,"tool_tokens":7},"output_tokens":2,"output_tokens_details":{"reasoning_tokens":0},"total_tokens":18446744073709551615}"#,
    );
}

#[test]
fn stream_tool_ids_keep_order_and_legacy_framing() {
    let mut input =
        GeminiResponseKernelInput::new(GeminiResponseKernelOperation::StreamToolCallIds);
    input.response = Some(r#"("one" "two", " \u3000", "\q", "one", "\u0061")"#);
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#"["one","two","one","\u0061"]"#,
    );

    input.response = Some(r#"["one", }]"#);
    assert_eq!(
        gemini_response_kernel(input),
        Err(KernelError::InvalidInput)
    );
}

#[test]
fn wrapped_response_copies_raw_members_and_replaces_only_literal_response_ids() {
    let source = r#" {
        "response": {
            "responseId": "old",
            "re\u0073ponseId" : "escaped",
            "kept"  : [1, 2],
            "responseId": "later"
        },
        "traceId":"root\u002dtrace"
    } "#;
    assert_eq!(
        gemini_response_normalize_response_envelope(source).unwrap(),
        br#"{"re\u0073ponseId" : "escaped","kept"  : [1, 2],"responseId":"root\u002dtrace"}"#,
    );
    let unwrapped = r#"  {"keep": [1, 2]}  "#;
    assert_eq!(
        gemini_response_normalize_response_envelope(unwrapped).unwrap(),
        unwrapped.as_bytes(),
    );
    assert_eq!(
        gemini_response_normalize_response_envelope(r#" {"response":} "#),
        Err(KernelError::InvalidInput),
    );
}

#[test]
fn conformance_checks_function_call_ids_in_the_first_candidate() {
    let acceptable = r#"{"responseId":"","candidates":[{"content":{"parts":[{"functionCall":{"id":"call\u002d1"}},{}]}},{"content":{"parts":[{"functionCall":null}]}}]}"#;
    assert_eq!(
        gemini_response_conformance_preserves_response_ids(acceptable),
        Ok(true),
    );
    let blank_id = r#"{"responseId":"seen","candidates":[{"content":{"parts":[{"functionCall":{"id":"old","id":"\u3000"}}]}}]}"#;
    assert_eq!(
        gemini_response_conformance_preserves_response_ids(blank_id),
        Ok(false),
    );
    let alias_only = r#"{"id":"alias","candidates":[]}"#;
    assert_eq!(
        gemini_response_conformance_preserves_response_ids(alias_only),
        Ok(false),
    );
}

#[test]
fn stream_events_retain_sequence_timestamp_raw_item_and_optional_fields() {
    use GeminiResponseKernelOperation::*;

    let mut input = GeminiResponseKernelInput::new(ResponseCreated);
    input.sequence_number = 9;
    input.created_at = 27;
    input.response_id = Some("resp\n\"雪");
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        r#"{"type":"response.created","sequence_number":9,"created_at":27,"response":{"id":"resp\n\"雪"}}"#.as_bytes(),
    );

    input.operation = OutputItemDone;
    input.response_id = Some("");
    input.item = Some(r#"{ "type": "message" }"#);
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#"{"type":"response.output_item.done","sequence_number":9,"item":{ "type": "message" },"response_id":""}"#,
    );

    input.operation = FunctionCallArgumentsDelta;
    input.signature = Some("");
    input.delta = Some("\t\u{1c}");
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#"{"type":"response.function_call_arguments.delta","sequence_number":9,"delta":"\t\u001c","thought_signature":""}"#,
    );
}

#[test]
fn stream_identifiers_keep_full_width_and_distinct_item_salts() {
    use GeminiResponseKernelOperation::*;

    for (operation, expected) in [
        (
            StreamOutputTextItemId,
            r#""msg_gemini_00000000-0000-0000-8000-000000000001""#,
        ),
        (
            StreamMediaItemId,
            r#""msg_gemini_media_00000000-0000-0000-8000-000000000002""#,
        ),
        (
            StreamCitationItemId,
            r#""msg_gemini_citations_00000000-0000-0000-8000-000000000003""#,
        ),
    ] {
        assert_eq!(
            gemini_response_kernel(GeminiResponseKernelInput::new(operation)).unwrap(),
            expected.as_bytes(),
        );
    }

    let mut input = GeminiResponseKernelInput::new(StreamOutputTextItemId);
    input.sequence_number = u64::MAX;
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#""msg_gemini_ffffffff-ffff-ffff-bfff-fffffffffffe""#,
    );
    input.operation = StreamFallbackToolCallId;
    input.summary_index = u64::MAX;
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#""call_gemini_18446744073709551615_18446744073709551615""#,
    );
}

#[test]
fn source_shapes_preserve_raw_arguments_optional_fields_and_empty_text() {
    use GeminiResponseKernelOperation::*;

    let mut input = GeminiResponseKernelInput::new(FunctionCallSource);
    input.call_id = Some("call \"雪");
    input.name = Some("run");
    input.arguments = Some(r#"{ "k": [1, true] }"#);
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        r#"{"candidates":[{"content":{"parts":[{"functionCall":{"id":"call \"雪","name":"run","args":{ "k": [1, true] }}}]}}]}"#.as_bytes(),
    );

    input.operation = ReasoningSource;
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#"{"candidates":[{"content":{"parts":[{"text":"","thought":true}]}}]}"#,
    );

    input.operation = ResponseValue;
    input.output = Some(r#"[{ "id": 1 }]"#);
    input.model = Some("");
    input.metadata = Some(r#"{ "m": false }"#);
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#"{"id":"","output":[{ "id": 1 }],"model":"","metadata":{ "m": false }}"#,
    );
}

#[test]
fn buffered_response_preserves_suppression_and_validation_order() {
    let mut input = GeminiResponseKernelInput::new(GeminiResponseKernelOperation::BufferedResponse);
    input.delta = Some("hidden");
    input.content = Some("[]");
    input.output = Some("[]");
    input.response = Some("01");
    input.reason_present = true;
    assert_eq!(
        gemini_buffered_response_kernel(input).unwrap(),
        br#"{"id":"","object":"response","model":"","output":[{"type":"message","role":"assistant","content":[]}],"status":"failed","error":{"code":"gemini_empty_response","message":"Gemini returned no visible response content."}}"#,
    );

    input.response = Some("0x");
    input.output = Some("malformed");
    assert_eq!(
        gemini_buffered_response_kernel(input),
        Err(GeminiBufferedResponseError::Kernel(
            KernelError::Structured(KernelIssue {
                domain: 7,
                kind: 1,
                field: 0,
                object_index: -1,
                byte_offset: 0,
                byte_length: 1,
                expected: 0,
            })
        )),
    );

    input.response = Some("0");
    assert_eq!(
        gemini_buffered_response_kernel(input),
        Err(GeminiBufferedResponseError::Kernel(
            KernelError::InvalidInput
        )),
    );
}

#[test]
fn streamed_tool_items_keep_overlapping_separators_and_explicit_namespace() {
    let mut added =
        GeminiResponseKernelInput::new(GeminiResponseKernelOperation::StreamAddedToolCallItem);
    added.name = Some("雪---");
    assert_eq!(
        gemini_response_kernel(added).unwrap(),
        "{\"type\":\"function_call\",\"call_id\":\"\",\"name\":\"-\",\"namespace\":\"雪\"}"
            .as_bytes(),
    );
    added.namespace = Some("");
    assert_eq!(
        gemini_response_kernel(added).unwrap(),
        "{\"type\":\"function_call\",\"call_id\":\"\",\"name\":\"雪---\",\"namespace\":\"\"}"
            .as_bytes(),
    );
    added.name = Some("apply_patch");
    assert_eq!(gemini_response_kernel(added).unwrap(), b"null");

    let completed = completed_tool_call_input("call", "mcp__local____", "{}");
    assert_eq!(
        gemini_response_kernel(completed).unwrap(),
        br#"{"type":"function_call","call_id":"call","name":"_","arguments":"{}","namespace":"mcp__local_"}"#,
    );
}

#[test]
fn stream_tool_calls_keep_optional_ids_and_original_delta_fragments() {
    let mut call = GeminiResponseKernelInput::new(GeminiResponseKernelOperation::StreamToolCall);
    call.sequence_number = u64::MAX;
    call.summary_index = 12;
    call.name = Some("");
    call.reason_present = true;
    call.signature = Some("");
    assert_eq!(
        gemini_response_kernel(call).unwrap(),
        br#"{"call_id":"call_gemini_18446744073709551615_12","name":"","arguments":"","thought_signature":""}"#,
    );
    call.call_id = Some("");
    call.reason_present = false;
    assert_eq!(
        gemini_response_kernel(call).unwrap(),
        br#"{"call_id":"","name":"tool_call","arguments":"","thought_signature":""}"#,
    );

    let mut delta =
        GeminiResponseKernelInput::new(GeminiResponseKernelOperation::StreamFunctionCallDelta);
    delta.response = Some(r#"{"name":3,"name":"","id":"\u2000","args": { "x" : "\uD83C\uDF31" }}"#);
    assert_eq!(
        gemini_response_kernel(delta).unwrap(),
        br#"{"name":"","arguments":"{ \"x\" : \"\\uD83C\\uDF31\" }"}"#,
    );
    delta.response = Some(r#"{"id":" \u0078 ","args":null}"#);
    assert_eq!(
        gemini_response_kernel(delta).unwrap(),
        br#"{"explicit_call_id":" \u0078 ","name":"tool_call","arguments":"null"}"#,
    );
}

#[test]
fn raw_stream_transform_keeps_first_part_and_function_call_presence() {
    let mut input =
        GeminiResponseKernelInput::new(GeminiResponseKernelOperation::StreamEventTransform);
    input.response = Some(
        r#"{"candidates":[{"content":{"parts":[{"text":"ignored","functionCall":{"id":"","args":{"x":"\uD83C\uDF31"}}}]}}]}"#,
    );
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#"{"status":"ok","event":"response.function_call_arguments.delta","value":{"type":"response.function_call_arguments.delta","call_id":"","delta":"{\"x\":\"\\uD83C\\uDF31\"}"}}"#,
    );
    input.response = Some(
        r#"{"candidates":[{"content":{"parts":[{"text":"","thought":true},{"text":"ignored"}]}}]}"#,
    );
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#"{"status":"ok","event":"response.reasoning_summary_text.delta","value":{"type":"response.reasoning_summary_text.delta","delta":""}}"#,
    );
    input.response = Some(r#"{"candidates":[{"content":{"parts":[null,{"text":"ignored"}]}}]}"#);
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#"{"status":"unsupported"}"#,
    );
    input.response = Some(r#"{"candidates":[{"content":{"parts":[{"text":"bad"}]}}]} trailing"#);
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#"{"status":"invalid"}"#
    );
}

#[test]
fn thought_signature_keeps_canonical_field_order_and_unknown_raw_keys() {
    let mut input = GeminiResponseKernelInput::new(
        GeminiResponseKernelOperation::FunctionCallArgumentsDeltaWithThoughtSignature,
    );
    input.response = Some(
        r#" { "delta":"\u0041", "call_id":null,"type":"response.function_call_arguments.delta","sequence_number":0,"sequence_number":0007 } "#,
    );
    input.signature = Some("");
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        br#"{"type":"response.function_call_arguments.delta","sequence_number":0007,"call_id":null,"delta":"\u0041","thought_signature":""}"#,
    );
    input.response = Some(
        r#" { "thought_signature":"old","extra": { "kept": true },"thought_\u0073ignature":false,"thought_signature":"older" } "#,
    );
    input.signature = Some("雪\n");
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        "{\"extra\":{ \"kept\": true },\"thought_\\u0073ignature\":false,\"thought_signature\":\"雪\\n\"}".as_bytes(),
    );
    input.signature = None;
    assert_eq!(
        gemini_response_kernel(input).unwrap(),
        input.response.unwrap().as_bytes(),
    );
    input.response = Some(" [1] ");
    input.signature = Some("ignored");
    assert_eq!(gemini_response_kernel(input).unwrap(), b" [1] ");
}
