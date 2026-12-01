use super::*;

#[test]
fn artifact_projection_keeps_first_alias_and_protects_static_context() {
    let first = "sc:0123456789abcdef";
    let second = "sc:fedcba9876543210";
    let value = serde_json::json!({
        "a": "@2=psc:0123456789abcdef @2=psc:fedcba9876543210",
        "input": [
            {"role": "system", "content": "@3=psc:fedcba9876543210 @2"},
            {"role": "user", "content": "東京🧭 (@2#L2-L3,1.) @3 @4"},
            {"content": first},
            {"developer": {"nested": "@2"}},
            {"role": "SYSTEM", "content": "psc:0123456789abcdef"},
        ],
        "instructions": "@2 psc:fedcba9876543210",
    });
    assert_eq!(
        artifact_aliases(&value),
        BTreeMap::from([("@2", first.to_string()), ("@3", second.to_string()),])
    );
    let range = RuntimeSmartContextLineRange { start: 2, end: 3 };
    assert_eq!(
        runtime_smart_context_collect_rehydratable_artifact_refs(&value),
        vec![
            RuntimeSmartContextArtifactReference {
                id: first.to_string(),
                marker: "@2#L2-L3,1".to_string(),
                line_range: Some(range),
                line_ranges: vec![range, RuntimeSmartContextLineRange { start: 1, end: 1 }],
            },
            RuntimeSmartContextArtifactReference {
                id: second.to_string(),
                marker: "@3".to_string(),
                line_range: None,
                line_ranges: vec![],
            },
            RuntimeSmartContextArtifactReference {
                id: first.to_string(),
                marker: "psc:0123456789abcdef".to_string(),
                line_range: None,
                line_ranges: vec![],
            },
        ]
    );
    assert_eq!(
        runtime_smart_context_collect_rehydratable_artifact_ref_ids(&value),
        [first, second]
    );
}

#[test]
fn artifact_projection_resolves_punctuation_unicode_and_multiple_ranges() {
    let id = format!("sc2:{}", "b".repeat(64));
    let aliases = BTreeMap::from([("@12", id.clone())]);
    let text = format!(
        "\u{2003}[@12#L9-L10,2-L4,0-2,8-7,999999999999999999999999] \"{id}\" @99 @12=psc:0123456789abcdef"
    );
    let mut references = Vec::new();
    append_artifact_references(&text, &aliases, &mut references).unwrap();
    assert_eq!(references.len(), 2);
    assert_eq!(references[0].id, id);
    assert_eq!(
        references[0].line_ranges,
        [
            RuntimeSmartContextLineRange { start: 9, end: 10 },
            RuntimeSmartContextLineRange { start: 2, end: 4 },
        ]
    );
    assert_eq!(references[1].id, id);
    assert!(references[1].line_ranges.is_empty());
}

#[test]
fn artifact_alias_ordering_keeps_first_of_many_repeated_declarations() {
    let first = "sc:0123456789abcdef";
    let declarations = (0..80)
        .map(|index| format!("@{}=psc:0123456789abcdef", index % 13))
        .chain((0..80).map(|index| format!("@{}=psc:fedcba9876543210", index % 13)))
        .collect::<Vec<_>>()
        .join(" ");
    let value = serde_json::json!({"input": [declarations, "@12 @1 @7"]});
    let aliases = artifact_aliases(&value);
    assert_eq!(aliases.len(), 13);
    assert!(aliases.values().all(|id| id == first));
    let references = runtime_smart_context_collect_rehydratable_artifact_refs(&value);
    assert_eq!(references.len(), 3);
    assert!(references.iter().all(|reference| reference.id == first));
}

#[test]
fn artifact_projection_preserves_request_and_grouped_marker_admission() {
    let id = "sc:0123456789abcdef";
    let value = serde_json::json!({
        "bare": id,
        "late": format!("{}psc:0123456789abcdef", " ".repeat(4 * 1024 * 1024 + 1)),
    });
    let request = runtime_smart_context_collect_rehydratable_artifact_refs(&value);
    assert_eq!(request.len(), 1);
    assert_eq!(request[0].marker, "psc:0123456789abcdef");
    let grouped = runtime_smart_context_rehydration_values(&value);
    assert_eq!(
        grouped
            .iter()
            .map(|group| group.pointer.as_str())
            .collect::<Vec<_>>(),
        ["/bare", "/late"],
    );
    assert_eq!(grouped[0].references[0].marker, id);
    assert_eq!(grouped[1].references, request);
}

#[test]
fn rehydration_projection_preserves_json_pointer_escapes_and_array_indexes() {
    let value = serde_json::json!({
        "a/b~c": [null, {"雪\n\"key": "sc:0123456789abcdef"}],
        "input": [{"role": "developer", "content": "psc:0123456789abcdef"}],
        "instructions": "psc:0123456789abcdef",
    });
    let values = runtime_smart_context_rehydration_values(&value);
    assert_eq!(values.len(), 1);
    assert_eq!(values[0].pointer, "/a~1b~0c/1/雪\n\"key");
    assert_eq!(values[0].references[0].id, "sc:0123456789abcdef");
    assert_eq!(
        value.pointer(&values[0].pointer).unwrap(),
        "sc:0123456789abcdef"
    );
}
