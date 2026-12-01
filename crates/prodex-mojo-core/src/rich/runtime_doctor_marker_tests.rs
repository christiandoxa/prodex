use super::*;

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
