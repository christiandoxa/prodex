use super::*;

#[test]
fn normalization_probe_preserves_lazy_success_and_error_statuses() {
    for (status, needs_body) in [
        (0, false),
        (200, false),
        (399, false),
        (400, true),
        (429, true),
        (65535, true),
    ] {
        assert_eq!(
            gemini_error_normalization_needs_body(status),
            Ok(needs_body)
        );
    }
}

#[test]
fn normalized_error_preserves_exact_json_and_checks_context_tags() {
    let raw =
        r#"{"parsed":false,"rate":false,"source":"unavailable","terminal":false,"value":null}"#;
    let mut nodes = vec![JsonNode {
        kind: JsonKind::Object,
        first_child: Some(1),
        next_sibling: None,
        parent: None,
        key: "",
        text: "",
        raw_start: 0,
        raw_length: raw.len(),
    }];
    for (index, (key, kind, text, literal)) in [
        ("parsed", JsonKind::False, "", "false"),
        ("rate", JsonKind::False, "", "false"),
        ("source", JsonKind::String, "unavailable", "\"unavailable\""),
        ("terminal", JsonKind::False, "", "false"),
        ("value", JsonKind::Null, "", "null"),
    ]
    .into_iter()
    .enumerate()
    {
        nodes.push(JsonNode {
            kind,
            first_child: None,
            next_sibling: (index < 4).then_some(index + 2),
            parent: Some(0),
            key,
            text,
            raw_start: raw.find(&format!("\"{key}\":")).unwrap() + key.len() + 3,
            raw_length: literal.len(),
        });
    }
    let expected = br#"{"error":{"code":"provider_error","gemini_error":{"message":"unavailable","status":500},"message":"unavailable","param":null,"type":"server_error"}}"#;
    assert_eq!(
        gemini_normalized_error_json(500, false, &nodes, raw),
        Ok(Some(expected.to_vec()))
    );
    assert_eq!(
        gemini_normalized_error_json(429, true, &nodes, raw),
        Ok(None)
    );
    nodes[3].kind = JsonKind::Null;
    let expected = br#"{"error":{"code":"provider_error","gemini_error":{"message":"Gemini upstream returned HTTP 500.","status":500},"message":"Gemini upstream returned HTTP 500.","param":null,"type":"server_error"}}"#;
    assert_eq!(
        gemini_normalized_error_json(500, false, &nodes, raw),
        Ok(Some(expected.to_vec()))
    );
    assert_eq!(
        gemini_normalized_error_json(500, false, &nodes, ""),
        Err(KernelError::InvalidInput)
    );
    nodes[1].kind = JsonKind::Null;
    assert_eq!(
        gemini_normalized_error_json(200, false, &nodes, raw),
        Err(KernelError::InvalidInput)
    );
}
