#![cfg(feature = "mojo-rich")]

use prodex_mojo_core::{
    MojoError,
    json::{
        JsonKind, JsonNode, transform_openai_chat_response, transform_openai_chat_stream_event,
    },
};

fn response_document() -> (Vec<JsonNode<'static>>, &'static str) {
    let raw = r#"{"fallback_created_at":123,"response":{"choices":[]}}"#;
    let fallback_start = raw.find("123").expect("fallback span");
    let response_start = raw.find(r#"{"choices":[]}"#).expect("response span");
    let choices_start = raw.find("[]").expect("choices span");
    (
        vec![
            JsonNode {
                kind: JsonKind::Object,
                first_child: Some(1),
                next_sibling: None,
                parent: None,
                key: "",
                text: "",
                raw_start: 0,
                raw_length: raw.len(),
            },
            JsonNode {
                kind: JsonKind::Number,
                first_child: None,
                next_sibling: Some(2),
                parent: Some(0),
                key: "fallback_created_at",
                text: "",
                raw_start: fallback_start,
                raw_length: 3,
            },
            JsonNode {
                kind: JsonKind::Object,
                first_child: Some(3),
                next_sibling: None,
                parent: Some(0),
                key: "response",
                text: "",
                raw_start: response_start,
                raw_length: raw.len() - response_start - 1,
            },
            JsonNode {
                kind: JsonKind::Array,
                first_child: None,
                next_sibling: None,
                parent: Some(2),
                key: "choices",
                text: "",
                raw_start: choices_start,
                raw_length: 2,
            },
        ],
        raw,
    )
}

#[test]
fn complete_response_boundary_uses_caller_tree_and_clock_default() {
    let (nodes, raw) = response_document();
    let body = transform_openai_chat_response(&nodes, raw).expect("response transform");
    assert_eq!(
        body,
        br#"{"id":"resp_prodex","object":"response","created_at":123,"model":"unknown","output":[]}"#
    );
}

#[test]
fn complete_response_boundary_rejects_invalid_tree_before_policy() {
    let (mut nodes, raw) = response_document();
    nodes[2].parent = None;
    assert_eq!(
        transform_openai_chat_response(&nodes, raw),
        Err(MojoError::InvalidInput)
    );
}

#[test]
fn stream_boundary_reports_unsupported_event_without_output() {
    let (nodes, raw) = response_document();
    assert_eq!(transform_openai_chat_stream_event(&nodes, raw), Ok(None));
}

#[test]
fn chat_bridge_response_preserves_unrenderable_plan_error() {
    let (nodes, raw) = response_document();
    assert_eq!(
        prodex_mojo_core::json::transform_chat_bridge_response(&nodes, raw),
        Err(MojoError::Capacity)
    );
}

#[test]
fn chat_bridge_metadata_boundary_returns_empty_object_without_a_first_choice() {
    let (nodes, raw) = response_document();
    assert_eq!(
        prodex_mojo_core::json::transform_chat_bridge_metadata(&nodes, raw).unwrap(),
        b"{}"
    );
}

#[test]
fn chat_bridge_usage_boundary_rejects_incorrect_context_shape() {
    let (nodes, raw) = response_document();
    assert_eq!(
        prodex_mojo_core::json::transform_chat_bridge_usage(&nodes, raw),
        Err(MojoError::InvalidInput)
    );
}
