use super::super::super::RuntimeSmartContextLineRange;
use super::super::text::ArtifactTextError;
use super::*;
use std::borrow::Cow;

#[test]
fn artifact_text_rehydrates_multiple_ranges_with_original_line_endings() {
    let mut store = RuntimeSmartContextArtifactStore::default();
    let artifact = store.insert_text("first\r\n東京🧭\r\nlast\r").unwrap();
    let marker = super::super::super::runtime_smart_context_artifact_ref(&artifact.id);
    let mut value = serde_json::json!({"input": [{"output": format!("need {marker}#L2-L99,1")}]});
    let references = runtime_smart_context_collect_rehydratable_artifact_refs(&value);
    assert_eq!(
        runtime_smart_context_rehydrate_ref_token_cost(&references[0], &store),
        Some(
            runtime_proxy_crate::smart_context_estimate_tokens_from_body_bytes(
                "東京🧭\nlast\r\nfirst".len()
            ) as usize
        )
    );
    let mut stats = RuntimeSmartContextTransformStats::default();
    runtime_smart_context_rehydrate_value(&mut value, &store, &mut stats);
    assert_eq!(value["input"][0]["output"], "need 東京🧭\nlast\r\nfirst");
    assert_eq!(stats.rehydration_performed, 1);

    let mut missing = serde_json::json!({"output": format!("{marker}#L100-L102")});
    let references = runtime_smart_context_collect_rehydratable_artifact_refs(&missing);
    assert_eq!(
        runtime_smart_context_rehydrate_ref_token_cost(&references[0], &store),
        None
    );
    let original = missing.clone();
    let mut stats = RuntimeSmartContextTransformStats::default();
    runtime_smart_context_rehydrate_value(&mut missing, &store, &mut stats);
    assert_eq!(missing, original);
    assert_eq!(stats.rehydration_performed, 0);
}

#[test]
fn artifact_text_preserves_ordered_cascading_replacements() {
    let mut store = RuntimeSmartContextArtifactStore::default();
    let second = store.insert_text("second body").unwrap();
    let second_marker = super::super::super::runtime_smart_context_artifact_ref(&second.id);
    let first = store
        .insert_text(&format!("first: {second_marker}"))
        .unwrap();
    let first_marker = super::super::super::runtime_smart_context_artifact_ref(&first.id);
    let mut value = serde_json::json!({"output": format!("{first_marker} {second_marker}")});
    let mut stats = RuntimeSmartContextTransformStats::default();
    runtime_smart_context_rehydrate_value(&mut value, &store, &mut stats);
    assert_eq!(value["output"], "first: second body second body");
    assert_eq!(stats.rehydration_planned, 2);
    assert_eq!(stats.rehydration_performed, 2);
}

fn artifact_reference(
    id: &str,
    marker: &str,
    ranges: &[(usize, usize)],
    legacy: Option<(usize, usize)>,
) -> RuntimeSmartContextArtifactReference {
    let range = |(start, end)| RuntimeSmartContextLineRange { start, end };
    RuntimeSmartContextArtifactReference {
        id: id.to_string(),
        marker: marker.to_string(),
        line_range: legacy.map(range),
        line_ranges: ranges.iter().copied().map(range).collect(),
    }
}

#[test]
fn artifact_lines_match_measurement_and_rendering() {
    for (source, ranges, legacy, expected) in [
        (
            "a\r\nb\nc",
            &[(1, 99), (3, 3)][..],
            None,
            Some("a\nb\nc\nc"),
        ),
        ("a\r", &[(1, 99)], None, Some("a\r")),
        ("a\n\n", &[(2, 2)], None, Some("")),
        ("\r\n", &[(1, 1)], None, Some("")),
        ("", &[(1, 1)], None, None),
        ("a\nb", &[(1, 1), (3, 4)], None, None),
        (
            "\0東京\r\n🧭\n",
            &[(2, usize::MAX), (1, 1)],
            None,
            Some("🧭\n\0東京"),
        ),
        ("a\nb", &[(usize::MAX, usize::MAX)], None, None),
        ("a\nb\nc", &[], Some((2, 3)), Some("b\nc")),
        ("a\nb\nc", &[(1, 1)], Some((2, 3)), Some("a")),
    ] {
        let reference = artifact_reference("sc:x", "psc:x", ranges, legacy);
        let selection = artifact_lines(source, &reference).unwrap();
        assert_eq!(
            selection.as_ref().map(|lines| lines.byte_len().unwrap()),
            expected.map(str::len),
            "{source:?}/{ranges:?}",
        );
        assert_eq!(
            selection.map(|lines| lines.render().unwrap()).as_deref(),
            expected,
            "{source:?}/{ranges:?}",
        );
    }

    for ranges in [[(0, 1), (3, 3)], [(3, 3), (2, 1)]] {
        let reference = artifact_reference("sc:x", "psc:x", &ranges, None);
        assert!(matches!(
            artifact_lines("a", &reference),
            Err(ArtifactTextError::InvalidInput),
        ));
    }

    let original = "unchanged\0東京🧭";
    let reference = artifact_reference("sc:x", "psc:x", &[], None);
    assert!(matches!(
        artifact_lines(original, &reference).unwrap().unwrap().render().unwrap(),
        Cow::Borrowed(text) if std::ptr::eq(text, original)
    ));
}

#[test]
fn artifact_replacement_preserves_marker_precedence_and_unicode_whitespace() {
    use ArtifactReplacement::{Complete, Continue};
    for (text, marker, replacement, legacy, expected) in [
        (
            " \u{2003}psc art psc:x\nsummary",
            "psc:x",
            "exact",
            None,
            Some(Complete("exact".into())),
        ),
        (
            "prodex-sc artifact prodex-artifact:sc:x\nsummary",
            "none",
            "exact",
            None,
            Some(Complete("exact".into())),
        ),
        (
            "psc art psc:x\nsummary",
            "psc:x",
            "line",
            Some((1, 1)),
            Some(Continue("psc art line\nsummary".into())),
        ),
        (
            "target psc:x",
            "target",
            "🧭",
            None,
            Some(Continue("🧭 psc:x".into())),
        ),
        (
            "prodex-artifact:sc:x psc:x",
            "none",
            "🧭",
            None,
            Some(Continue("🧭 psc:x".into())),
        ),
        (
            "psc:x/psc:x",
            "none",
            "🧭",
            None,
            Some(Continue("🧭/🧭".into())),
        ),
        (
            " \u{2003}sc:x\n",
            "none",
            "exact",
            None,
            Some(Continue("exact".into())),
        ),
        ("aaaaa", "aa", "x", None, Some(Continue("xxa".into()))),
        ("東京🧭", "", "|", None, Some(Continue("|東|京|🧭|".into()))),
        ("psc:x", "psc:x", "", None, Some(Continue("".into()))),
        ("unchanged", "none", "exact", None, None),
    ] {
        let reference = artifact_reference("sc:x", marker, &[], legacy);
        assert_eq!(
            replace_artifact_reference(text, &reference, Cow::Borrowed(replacement)).unwrap(),
            expected,
            "{text:?}/{marker:?}",
        );
    }

    for (id, marker) in [
        ("sc2:x", "psc2:x"),
        ("legacy東京", "psc:legacy東京"),
        ("", "psc:"),
    ] {
        let reference = artifact_reference(id, "missing", &[], None);
        assert_eq!(
            replace_artifact_reference(
                &format!("need {marker}"),
                &reference,
                Cow::Borrowed("body")
            )
            .unwrap(),
            Some(Continue("need body".into())),
        );
    }
}

#[test]
fn artifact_replacement_handles_long_repeated_prefixes() {
    let text = format!("{}b", "a".repeat(120_000));
    let marker = format!("{}b", "a".repeat(1_000));
    let reference = artifact_reference("sc:x", &marker, &[], None);
    assert_eq!(
        replace_artifact_reference(&text, &reference, Cow::Borrowed("X")).unwrap(),
        Some(ArtifactReplacement::Continue(format!(
            "{}X",
            "a".repeat(119_000)
        ))),
    );
}
