use super::*;

#[test]
fn runtime_doctor_reason_spans_are_mojo_owned_with_strict_abi() {
    for (value, expected) in [
        ("", vec![]),
        ("-", vec![]),
        (",,,", vec![]),
        ("one", vec!["one"]),
        (
            "  first, \u{2003}- , second , , 東京\u{a0}",
            vec!["first", "second", "東京"],
        ),
        ("-ish, --, -", vec!["-ish", "--"]),
    ] {
        assert_eq!(
            runtime_doctor_split_reason_field(value).unwrap(),
            expected,
            "{value}"
        );
    }
    let source = view(" one, two ");
    let mut count = -1_i64;
    let result = mojo_mut_pointer_address(&mut count);
    let input = mojo_pointer_address(&source);
    let call = |version, output, capacity| unsafe {
        prodex_mojo_runtime_doctor_reason_spans_v1(version, input, output, capacity, result)
    };
    assert_eq!(call(2, 0, 0), 4);
    assert_eq!(call(1, 0, 3), 1);
    assert_eq!(count, -1);
    assert_eq!(call(1, 0, 0), 0);
    assert_eq!(count, 2);
    let mut spans = [0_u64; 4];
    let output = mojo_mut_pointer_address(spans.as_mut_ptr());
    assert_eq!(call(1, output, 1), 3);
    assert_eq!(call(1, output, 2), 0);
    assert_eq!(spans, [1, 4, 6, 9]);
}

#[test]
fn runtime_doctor_log_marker_token_matching_has_strict_compiled_abi() {
    for (message, marker, expected) in [
        (
            "[date] smart_context_autopilot request=3",
            "smart_context_autopilot",
            true,
        ),
        (
            "other\u{2003}('smart_context_autopilot'),",
            "smart_context_autopilot",
            true,
        ),
        (
            "smart_context_autopilot=3",
            "smart_context_autopilot",
            false,
        ),
        (
            "prefix_smart_context_autopilot",
            "smart_context_autopilot",
            false,
        ),
        ("...", "", true),
        ("", "", false),
    ] {
        assert_eq!(
            runtime_doctor_log_message_has_marker(message, marker).unwrap(),
            expected
        );
    }
    let message = view("smart_context_autopilot");
    let marker = view("smart_context_autopilot");
    let mut result = -1_i64;
    let invoke = |version, message_address, result_address| unsafe {
        prodex_mojo_runtime_doctor_log_message_has_marker_v1(
            version,
            message_address,
            mojo_pointer_address(&marker),
            result_address,
        )
    };
    let valid = mojo_pointer_address(&message);
    let output = mojo_mut_pointer_address(&mut result);
    assert_eq!(invoke(2, valid, output), 1);
    assert_eq!(invoke(1, 0, output), 1);
    assert_eq!(invoke(1, valid, 0), 1);
    assert_eq!(result, -1);
    assert_eq!(invoke(1, valid, output), 0);
    assert_eq!(result, 1);
}

#[test]
fn runtime_doctor_log_value_filter_is_mojo_owned() {
    assert!(runtime_doctor_log_value_is_ignored("").unwrap());
    assert!(runtime_doctor_log_value_is_ignored("-").unwrap());
    assert!(!runtime_doctor_log_value_is_ignored(" - ").unwrap());
    assert!(!runtime_doctor_log_value_is_ignored("value").unwrap());
}

#[test]
fn runtime_doctor_message_marker_selection_preserves_event_and_fallback_precedence() {
    let exact = "selection_pick profile=alpha";
    assert_eq!(
        runtime_doctor_parse_message_offsets(exact)
            .unwrap()
            .marker
            .map(|(start, end)| &exact[start..end]),
        Some("selection_pick")
    );

    let prefixed = "notice request_id=req-1 selection_pick profile=alpha";
    assert_eq!(
        runtime_doctor_parse_message_offsets(prefixed)
            .unwrap()
            .marker
            .map(|(start, end)| &prefixed[start..end]),
        Some("selection_pick")
    );

    let fields_first = "request=7 selection_pick profile=alpha";
    assert_eq!(
        runtime_doctor_parse_message_offsets(fields_first)
            .unwrap()
            .marker
            .map(|(start, end)| &fields_first[start..end]),
        Some("selection_pick")
    );

    assert_eq!(
        runtime_doctor_parse_message_offsets("notice unknown=value")
            .unwrap()
            .marker,
        None
    );
}

#[test]
fn runtime_doctor_marker_classifier_accepts_known_and_rejects_unknown() {
    assert!(runtime_doctor_marker_known("selection_pick").unwrap());
    assert!(runtime_doctor_marker_known("websocket_connect_overflow_rejected").unwrap());
    assert!(!runtime_doctor_marker_known("not_a_runtime_marker").unwrap());
}
