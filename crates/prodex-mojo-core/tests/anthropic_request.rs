#![cfg(feature = "mojo-rich")]

use prodex_mojo_core::rich::{
    AnthropicRequestKernelInput, AnthropicRequestKernelOperation, anthropic_request_kernel,
};
use prodex_mojo_core::{MojoError, MojoIssue};

fn run(input: AnthropicRequestKernelInput<'_>) -> String {
    String::from_utf8(anthropic_request_kernel(input).expect("Anthropic kernel"))
        .expect("Anthropic UTF-8 output")
}

#[test]
fn web_search_result_sources_filter_malformed_fields_and_keep_order() {
    let content = r#"{"content":[{"url":"https://example.com/one","title":"🦀"},{"url":false,"title":"ignored"},{"url":"https://example.com/two","title":7},{"url":""},"ignored"]}"#;
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::WebSearchResult);
    input.content = Some(content);

    assert_eq!(
        run(input),
        r#"[{"type":"url","url":"https://example.com/one","title":"🦀"},{"type":"url","url":"https://example.com/two"},{"type":"url","url":""}]"#
    );
}

#[test]
fn web_search_result_updates_only_the_last_matching_call() {
    let blocks = r#"[{"type":"web_search_call","id":"duplicate","status":"completed","action":{"type":"search","queries":["first"],"sources":[]}},{"type":"web_search_call","id":"duplicate","status":"completed","action":{"type":"search","queries":["last"],"sources":[]}}]"#;
    let content = r#"{"tool_use_id":"duplicate","content":[{"url":"https://example.com/result","title":"Result"}]}"#;
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::WebSearchResult);
    input.choice_kind = 1;
    input.blocks = Some(blocks);
    input.content = Some(content);

    assert_eq!(
        run(input),
        r#"[{"type":"web_search_call","id":"duplicate","status":"completed","action":{"type":"search","queries":["first"],"sources":[]}},{"type":"web_search_call","id":"duplicate","status":"completed","action":{"type":"search","queries":["last"],"sources":[{"type":"url","url":"https://example.com/result","title":"Result"}]}}]"#
    );
}

#[test]
fn web_search_call_accepts_incomplete_stream_input() {
    let id = r#""srv_1""#;
    let input_json = r#"{"query":"unfinished""#;
    let sources = "[]";
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::WebSearchCall);
    input.stream = true;
    input.choice_kind = 1;
    input.id = Some(id);
    input.input = Some(input_json);
    input.blocks = Some(sources);

    assert_eq!(
        run(input),
        r#"{"type":"web_search_call","id":"srv_1","status":"in_progress","action":{"type":"search","queries":[],"sources":[]}}"#
    );
}

#[test]
fn web_search_call_stream_preserves_query_array_values() {
    let id = r#""srv_1""#;
    let input_json = r#"{"queries":["query",7,{"kind":"legacy"}]}"#;
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::WebSearchCall);
    input.stream = true;
    input.choice_kind = 1;
    input.id = Some(id);
    input.input = Some(input_json);
    input.blocks = Some("[]");

    assert_eq!(
        run(input),
        r#"{"type":"web_search_call","id":"srv_1","status":"in_progress","action":{"type":"search","queries":["query",7,{"kind":"legacy"}],"sources":[]}}"#
    );
}

#[test]
fn web_search_preserves_raw_keys_and_partial_stream_members() {
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::WebSearchCall);
    input.id = Some(r#""search_1""#);
    input.stream = true;
    input.input = Some(r#"{"qu\u0065ry":"escaped key","query":"first 🦀" unfinished}"#);
    assert_eq!(
        run(input),
        r#"{"type":"web_search_call","id":"search_1","status":"completed","action":{"type":"search","queries":["first 🦀"],"sources":[]}}"#
    );

    input.stream = false;
    input.input = None;
    input.content =
        Some(r#"{"input":{"query":false,"query":"later","queries":["one",7,"t\u0077o"]}}"#);
    assert_eq!(
        run(input),
        r#"{"type":"web_search_call","id":"search_1","status":"completed","action":{"type":"search","queries":["one","t\u0077o"],"sources":[]}}"#
    );
}

#[test]
fn tool_use_item_retains_fragment_bytes_and_anthropic_depth_limit() {
    let mut input = AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::ToolUseItem);
    input.id = Some(r#""call_1""#);
    input.name = Some(r#""run\u002dtool""#);
    input.namespace = Some(r#""group""#);
    input.arguments = Some(r#" { "body": ["🦀", null] }"#);
    let accepted = format!("{}0{}", "[".repeat(128), "]".repeat(128));
    input.messages = Some(&accepted);
    assert_eq!(
        run(input),
        r#"{"type":"function_call","call_id":"call_1","name":"run\u002dtool","arguments": { "body": ["🦀", null] },"namespace":"group"}"#
    );

    let rejected = format!("{}0{}", "[".repeat(129), "]".repeat(129));
    input.messages = Some(&rejected);
    assert_eq!(
        anthropic_request_kernel(input),
        Err(MojoError::Structured(MojoIssue {
            domain: 9,
            kind: 1,
            field: 0,
            object_index: -1,
            byte_offset: 0,
            byte_length: 0,
            expected: 0,
        }))
    );
}

#[test]
fn response_envelope_defaults_missing_and_non_string_identifiers() {
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::ResponseEnvelope);
    input.model = Some("1");
    input.blocks = Some("[]");
    input.created_at = 123;

    assert_eq!(
        run(input),
        r#"{"id":"resp_anthropic","object":"response","created_at":123,"model":"unknown","output":[]}"#
    );
}

#[test]
fn response_envelope_raw_source_preserves_presence_and_overflow_policy() {
    let source = r#"{"id":null,"model":1,"usage":{"input_tokens":18446744073709551615,"output_tokens":1,"server_tool_use":{"web_search_requests":0}},"stop_reason":null}"#;
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::ResponseEnvelope);
    input.choice_kind = -1;
    input.content = Some(source);
    input.blocks = Some("[]");
    input.created_at = 123;

    assert_eq!(
        run(input),
        r#"{"id":"resp_anthropic","object":"response","created_at":123,"model":"unknown","output":[],"usage":{"input_tokens":18446744073709551615,"output_tokens":1,"total_tokens":18446744073709551615},"tool_usage":{"web_search":{"num_requests":0}},"metadata":{"anthropic":{"stop_reason":null}}}"#
    );

    let source = r#"{"usage":{"input_tokens":18446744073709551616,"output_tokens":true}}"#;
    input.content = Some(source);
    assert_eq!(
        run(input),
        r#"{"id":"resp_anthropic","object":"response","created_at":123,"model":"unknown","output":[],"usage":{"input_tokens":0,"output_tokens":0,"total_tokens":0}}"#
    );
}

#[test]
fn response_envelope_raw_source_keeps_first_values_and_legacy_counter_tokens() {
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::ResponseEnvelope);
    input.choice_kind = -1;
    input.content = Some(
        r#"{"id":false,"id":"duplicate","model":"model\u002d1","usage":{"input_tokens":0003,"output_tokens":18446744073709551616,"server_tool_use":{"web_search_requests":00,"web_search_requests":1}},"stop_reason":null,"stop_reason":"duplicate"}"#,
    );
    input.blocks = Some("[]");
    input.created_at = 123;
    assert_eq!(
        run(input),
        r#"{"id":"resp_anthropic","object":"response","created_at":123,"model":"model\u002d1","output":[],"usage":{"input_tokens":3,"output_tokens":0,"total_tokens":3},"metadata":{"anthropic":{"stop_reason":null}}}"#
    );
}

#[test]
fn response_envelope_raw_source_fails_closed_for_malformed_and_oversized_input() {
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::ResponseEnvelope);
    input.choice_kind = -1;
    input.content = Some(r#"{"usage":}"#);
    input.blocks = Some("[]");
    assert!(anthropic_request_kernel(input).is_err());

    let oversized = format!(r#"{{"padding":"{}"}}"#, "x".repeat(4 * 1024 * 1024));
    input.content = Some(&oversized);
    assert!(anthropic_request_kernel(input).is_err());
}

#[test]
fn response_output_applies_plan_and_attaches_last_matching_search_result() {
    let blocks = r#"[{"type":"text","text":"before 🦀"},{"type":"server_tool_use","id":"srv_duplicate","name":"web_search","input":{"query":"first"}},{"type":"server_tool_use","id":"srv_duplicate","name":"web_search","input":{"query":"last"}},{"type":"web_search_tool_result","tool_use_id":"srv_duplicate","content":[{"url":"https://example.com/result","title":"Result"}]},{"type":"thinking","thinking":"hidden \"step\""}]"#;
    let materialized = r#"[null,{"type":"web_search_call","id":"srv_duplicate","status":"completed","action":{"type":"search","queries":["first"],"sources":[]}},{"type":"web_search_call","id":"srv_duplicate","status":"completed","action":{"type":"search","queries":["last"],"sources":[]}},null,null]"#;
    let plan = r#"[{"kind":0,"start":0,"count":1,"input_index":0},{"kind":2,"start":0,"count":0,"input_index":1},{"kind":2,"start":0,"count":0,"input_index":2},{"kind":3,"start":0,"count":0,"input_index":3},{"kind":4,"start":0,"count":0,"input_index":4}]"#;
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::ResponseOutput);
    input.blocks = Some(blocks);
    input.content = Some(materialized);
    input.arguments = Some(plan);

    assert_eq!(
        run(input),
        r#"[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"before 🦀"}]},{"type":"web_search_call","id":"srv_duplicate","status":"completed","action":{"type":"search","queries":["first"],"sources":[]}},{"type":"web_search_call","id":"srv_duplicate","status":"completed","action":{"type":"search","queries":["last"],"sources":[{"type":"url","url":"https://example.com/result","title":"Result"}]}},{"type":"reasoning","summary":[{"type":"summary_text","text":"hidden \"step\""}]}]"#
    );
}

#[test]
fn response_output_keeps_search_order_and_raw_id_matching() {
    let blocks = r#"[
        {"tool_use_id":"search","content":[{"url":"https://example.com/early"}]},
        {"id":"search","input":{"query":"first"}},
        {"tool_use_id":"s\u0065arch","content":[{"url":"https://example.com/escaped"}]},
        {"tool_use_id":"search","content":[{"url":"https://example.com/first"}]},
        {"id":"search","input":{"query":"last"}},
        {"tool_use_id":"search","content":[{"url":"https://example.com/replaced"}]},
        {"tool_use_id":"search","content":[{"url":"https://example.com/last"}]}
    ]"#;
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::ResponseOutput);
    input.blocks = Some(blocks);
    input.content = Some("[null,null,null,null,null,null,null]");
    let plan = [3, 2, 3, 3, 2, 3, 3]
        .into_iter()
        .enumerate()
        .map(|(index, kind)| {
            format!(r#"{{"kind":{kind},"start":0,"count":0,"input_index":{index}}}"#)
        })
        .collect::<Vec<_>>()
        .join(",");
    let plan = format!("[{plan}]");
    input.arguments = Some(&plan);
    assert_eq!(
        run(input),
        r#"[{"type":"web_search_call","id":"search","status":"completed","action":{"type":"search","queries":["first"],"sources":[{"type":"url","url":"https://example.com/first"}]}},{"type":"web_search_call","id":"search","status":"completed","action":{"type":"search","queries":["last"],"sources":[{"type":"url","url":"https://example.com/last"}]}}]"#
    );
}

#[test]
fn response_output_enforces_array_item_limit() {
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::ResponseOutput);
    input.arguments = Some("[]");
    let exact = format!("[{}null]", "null,".repeat(65_535));
    input.blocks = Some(&exact);
    input.content = Some(&exact);
    assert_eq!(run(input), "[]");

    let oversized = format!("[{}null]", "null,".repeat(65_536));
    input.blocks = Some(&oversized);
    input.content = Some(&oversized);
    assert_eq!(
        anthropic_request_kernel(input),
        Err(MojoError::InvalidInput)
    );
}

#[test]
fn stream_event_kernel_preserves_finish_and_error_shapes() {
    let mut input = AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::StreamEvent);
    input.content = Some(r#"{"type":"content_block_delta","delta":{"type":"text_delta"}}"#);
    let output = anthropic_request_kernel(input).expect("stream event");
    assert_eq!(output[0], 1);
    assert_eq!(
        String::from_utf8(output[1..].to_vec()).expect("stream event UTF-8"),
        "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"output_index\":0,\"delta\":\"\"}\n\n"
    );

    input.content = Some(r#"{"type":"error"}"#);
    let output = anthropic_request_kernel(input).expect("stream error");
    assert_eq!(output[0], 1);
    assert_eq!(
        String::from_utf8(output[1..].to_vec()).expect("stream error UTF-8"),
        "event: error\ndata: {\"type\":\"error\",\"error\":null}\n\n"
    );
}

#[test]
fn stream_event_keeps_wire_index_order_and_distinguishes_omission_from_rejection() {
    let mut input = AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::StreamEvent);
    input.content = Some(
        r#"{"type":"content_block_start","index":null,"index":4,"content_block":{"type":"server_tool_use","id":"search_1","name":"web_search","input":{"queries":["first",7,"second"]}}}"#,
    );
    assert_eq!(
        anthropic_request_kernel(input).unwrap(),
        b"\x01event: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":null,\"item\":{\"type\":\"web_search_call\",\"id\":\"search_1\",\"status\":\"in_progress\",\"action\":{\"type\":\"search\",\"queries\":[\"first\",\"second\"],\"sources\":[]}}}\n\n",
    );

    input.content = Some(r#"{"type":"content_block_start","content_block":null}"#);
    assert_eq!(
        anthropic_request_kernel(input).unwrap(),
        b"\x02Anthropic content block requires type"
    );

    input.content = Some(
        r#"{"type":"content_block_start","content_block":{"type":"server_tool_use","name":"web_\u0073earch"}}"#,
    );
    assert_eq!(anthropic_request_kernel(input).unwrap(), [0]);
}
