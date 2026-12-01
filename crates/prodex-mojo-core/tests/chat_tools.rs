#![cfg(feature = "mojo-rich")]

use prodex_mojo_core::{
    MojoError,
    json::{ChatToolOperation, JsonKind, JsonNode, transform_chat_tools},
};

fn document<'a>(raw: &'a str) -> Vec<JsonNode<'a>> {
    vec![
        JsonNode {
            kind: JsonKind::Array,
            first_child: Some(1),
            next_sibling: None,
            parent: None,
            key: "",
            text: "",
            raw_start: 0,
            raw_length: raw.len(),
        },
        JsonNode {
            kind: JsonKind::String,
            first_child: None,
            next_sibling: Some(2),
            parent: Some(0),
            key: "",
            text: " mcp__x ",
            raw_start: 1,
            raw_length: 10,
        },
        JsonNode {
            kind: JsonKind::String,
            first_child: None,
            next_sibling: None,
            parent: Some(0),
            key: "",
            text: " b ",
            raw_start: 12,
            raw_length: 5,
        },
    ]
}

#[test]
fn parsed_json_bridge_checks_links_ranges_and_utf8_boundaries() {
    let raw = r#"[" mcp__x "," b "]"#;
    let nodes = document(raw);
    assert_eq!(
        transform_chat_tools(&nodes, raw, ChatToolOperation::FlattenName, false).unwrap(),
        Some(br#""mcp__x__b""#.to_vec())
    );
    for (node, field, bad) in [(0, 0, 0), (0, 0, 3), (1, 1, 1), (1, 2, 1), (2, 2, 1)] {
        let mut invalid = nodes.clone();
        match field {
            0 => invalid[node].first_child = Some(bad),
            1 => invalid[node].next_sibling = Some(bad),
            _ => invalid[node].parent = Some(bad),
        }
        assert_eq!(
            transform_chat_tools(&invalid, raw, ChatToolOperation::FlattenName, false),
            Err(MojoError::InvalidInput)
        );
    }
    let mut invalid = nodes.clone();
    invalid[1].raw_length = usize::MAX;
    assert_eq!(
        transform_chat_tools(&invalid, raw, ChatToolOperation::FlattenName, false),
        Err(MojoError::InvalidInput)
    );
    assert_eq!(
        transform_chat_tools(&[], raw, ChatToolOperation::Tools, false),
        Err(MojoError::InvalidInput)
    );
}

#[test]
fn complete_json_bridge_is_reentrant() {
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..500 {
                    let raw = r#"[" mcp__x "," b "]"#;
                    assert_eq!(
                        transform_chat_tools(
                            &document(raw),
                            raw,
                            ChatToolOperation::FlattenName,
                            false
                        )
                        .unwrap(),
                        Some(br#""mcp__x__b""#.to_vec())
                    );
                }
            });
        }
    });
}

#[test]
fn flatten_name_preserves_json_escaping() {
    let raw = r#"[" mcp__x ","quote\"slash\\line\nnul\u0000🦀"]"#;
    let mut nodes = document(raw);
    nodes[2].text = "quote\"slash\\line\nnul\0🦀";
    nodes[2].raw_length = raw.len() - nodes[2].raw_start - 1;
    let result = transform_chat_tools(&nodes, raw, ChatToolOperation::FlattenName, false).unwrap();
    assert_eq!(
        result,
        Some(r#""mcp__x__quote\"slash\\line\nnul\u0000🦀""#.as_bytes().to_vec())
    );
    nodes[2].raw_length -= 2;
    assert_eq!(
        transform_chat_tools(&nodes, raw, ChatToolOperation::FlattenName, false),
        Err(MojoError::InvalidInput)
    );
}
