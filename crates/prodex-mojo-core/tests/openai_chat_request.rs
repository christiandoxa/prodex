#![cfg(feature = "mojo-rich")]

use prodex_mojo_core::{
    MojoError,
    json::{JsonKind, JsonNode, OpenAiChatRequestTransform, transform_openai_chat_request},
};

fn document<'a>() -> (Vec<JsonNode<'a>>, &'static str) {
    let raw = "{}";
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
                raw_length: 2,
            },
            JsonNode {
                kind: JsonKind::String,
                first_child: None,
                next_sibling: Some(2),
                parent: Some(0),
                key: "provider",
                text: "Anthropic",
                raw_start: 0,
                raw_length: 0,
            },
            JsonNode {
                kind: JsonKind::String,
                first_child: None,
                next_sibling: Some(3),
                parent: Some(0),
                key: "default_model",
                text: "default-model",
                raw_start: 0,
                raw_length: 0,
            },
            JsonNode {
                kind: JsonKind::Object,
                first_child: Some(4),
                next_sibling: None,
                parent: Some(0),
                key: "request",
                text: "",
                raw_start: 0,
                raw_length: 0,
            },
            JsonNode {
                kind: JsonKind::String,
                first_child: None,
                next_sibling: None,
                parent: Some(3),
                key: "input",
                text: "hello",
                raw_start: 0,
                raw_length: 0,
            },
        ],
        raw,
    )
}

#[test]
fn complete_request_boundary_returns_one_authoritative_body() {
    let (nodes, raw) = document();
    let OpenAiChatRequestTransform::Body(body) =
        transform_openai_chat_request(&nodes, raw).expect("request transform")
    else {
        panic!("valid request unexpectedly rejected");
    };
    let text = String::from_utf8(body).expect("valid UTF-8");
    assert_eq!(
        text,
        r#"{"messages":[{"content":"hello","role":"user"}],"model":"default-model","stream":false}"#
    );
}

#[test]
fn complete_request_boundary_rejects_invalid_json_tree_before_calling_policy() {
    let (mut nodes, raw) = document();
    nodes[4].parent = Some(0);
    assert_eq!(
        transform_openai_chat_request(&nodes, raw),
        Err(MojoError::InvalidInput)
    );
}

#[test]
fn request_array_presence_preserves_empty_first_text_field() {
    let (mut nodes, raw) = document();
    nodes[4] = JsonNode {
        kind: JsonKind::Array,
        first_child: Some(5),
        text: "",
        ..nodes[4]
    };
    let part = JsonNode {
        kind: JsonKind::Object,
        first_child: Some(6),
        parent: Some(4),
        key: "",
        ..nodes[4]
    };
    let field = JsonNode {
        kind: JsonKind::String,
        first_child: None,
        parent: Some(5),
        key: "text",
        ..part
    };
    nodes.extend([
        part,
        JsonNode {
            next_sibling: Some(7),
            ..field
        },
        JsonNode {
            key: "content",
            text: "present via content",
            ..field
        },
    ]);
    let expected =
        br#"{"messages":[{"content":"","role":"user"}],"model":"default-model","stream":false}"#;
    assert_eq!(
        transform_openai_chat_request(&nodes, raw),
        Ok(OpenAiChatRequestTransform::Body(expected.to_vec()))
    );
}

#[test]
fn complete_request_boundary_is_reentrant() {
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..200 {
                    let (nodes, raw) = document();
                    assert!(matches!(
                        transform_openai_chat_request(&nodes, raw).unwrap(),
                        OpenAiChatRequestTransform::Body(_)
                    ));
                }
            });
        }
    });
}
