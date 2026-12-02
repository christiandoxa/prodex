use super::*;
use crate::json::JsonKind;

fn node<'a>(kind: JsonKind, key: &'a str, text: &'a str) -> JsonNode<'a> {
    JsonNode {
        kind,
        first_child: None,
        next_sibling: None,
        parent: None,
        key,
        text,
        raw_start: 0,
        raw_length: 0,
    }
}

#[test]
fn memory_estimate_counts_payloads_and_ignores_the_synthetic_array() {
    let nodes = [
        node(JsonKind::Array, "", ""),
        node(JsonKind::Number, "key", ""),
        node(JsonKind::False, "", ""),
        node(JsonKind::String, "x", "é"),
    ];
    let layout = JsonMemoryLayout {
        value_bytes: 32,
        bool_bytes: 1,
        number_bytes: 16,
    };
    assert_eq!(conversation_estimated_bytes(&nodes, 4, layout), Ok(123));
    assert_eq!(conversation_estimated_bytes(&nodes[..1], 4, layout), Ok(4));
    assert_eq!(
        conversation_estimated_bytes(&nodes, usize::MAX, layout),
        Ok(usize::MAX)
    );
    assert_eq!(
        conversation_estimated_bytes(&[], 4, layout),
        Err(KernelError::InvalidInput)
    );
    assert_eq!(
        conversation_estimated_bytes(&nodes[1..], 4, layout),
        Err(KernelError::InvalidInput)
    );
}

#[test]
fn memory_estimate_rejects_inconsistent_typed_facts() {
    let layout = JsonMemoryLayout {
        value_bytes: 32,
        bool_bytes: 1,
        number_bytes: 16,
    };
    let root = node(JsonKind::Array, "", "");
    assert_eq!(
        conversation_estimated_bytes(
            &[root],
            0,
            JsonMemoryLayout {
                value_bytes: 0,
                ..layout
            },
        ),
        Err(KernelError::InvalidInput)
    );
    for nodes in [
        [
            node(JsonKind::Array, "key", ""),
            node(JsonKind::False, "", ""),
        ],
        [root, node(JsonKind::False, "", "unexpected text")],
    ] {
        assert_eq!(
            conversation_estimated_bytes(&nodes, usize::MAX, layout),
            Err(KernelError::InvalidInput)
        );
    }
}
