#![cfg(feature = "mojo-rich")]
#![allow(unsafe_code)]
use prodex_mojo_core::rich::{
    RUNTIME_DOCTOR_FALLBACK_REASON_SOURCE_DECISION,
    RUNTIME_DOCTOR_FALLBACK_REASON_SOURCE_EVENT_REASONS,
    RUNTIME_DOCTOR_FALLBACK_REASON_SOURCE_SELF_CHECK, runtime_doctor_log_value_is_ignored,
    runtime_doctor_marker_known, runtime_doctor_marker_semantics,
    runtime_doctor_smart_context_decision_is_fallback,
    runtime_doctor_smart_context_fallback_reason_source,
};

#[test]
fn smart_context_fallback_decision_uses_mojo_authority() {
    assert!(!runtime_doctor_smart_context_decision_is_fallback("rewritten").unwrap());
    assert!(!runtime_doctor_smart_context_decision_is_fallback("pass_through").unwrap());
    assert!(runtime_doctor_smart_context_decision_is_fallback("self_check_passthrough").unwrap());
    assert!(runtime_doctor_smart_context_decision_is_fallback("require_exact").unwrap());
}

#[test]
fn log_value_absence_policy_uses_mojo_authority() {
    assert!(runtime_doctor_log_value_is_ignored("").unwrap());
    assert!(runtime_doctor_log_value_is_ignored("-").unwrap());
    assert!(!runtime_doctor_log_value_is_ignored(" - ").unwrap());
    assert!(!runtime_doctor_log_value_is_ignored("value").unwrap());
}

#[test]
fn smart_context_fallback_reason_source_uses_mojo_authority() {
    assert_eq!(
        runtime_doctor_smart_context_fallback_reason_source("require_exact", true, 1).unwrap(),
        RUNTIME_DOCTOR_FALLBACK_REASON_SOURCE_EVENT_REASONS,
    );
    assert_eq!(
        runtime_doctor_smart_context_fallback_reason_source("self_check_passthrough", true, 0,)
            .unwrap(),
        RUNTIME_DOCTOR_FALLBACK_REASON_SOURCE_SELF_CHECK,
    );
    assert_eq!(
        runtime_doctor_smart_context_fallback_reason_source("require_exact", true, 0).unwrap(),
        RUNTIME_DOCTOR_FALLBACK_REASON_SOURCE_DECISION,
    );
}

#[test]
fn long_unknown_marker_is_not_an_invalid_event() {
    for length in [0, 1, 255, 256, 257, 4096, 1_048_640] {
        for symbol in ["x", "🦀"] {
            let text = symbol.repeat(length);
            assert!(!runtime_doctor_marker_known(&text).unwrap());
            let semantics = runtime_doctor_marker_semantics(&text).unwrap();
            assert_eq!(
                (
                    semantics.timeline_phase,
                    semantics.selection_bucket,
                    semantics.route_action,
                    semantics.failure_class
                ),
                (0, 0, 0, 0)
            );
        }
    }
    assert!(runtime_doctor_marker_known("runtime_proxy_queue_overloaded").unwrap());
    assert!(runtime_doctor_marker_known("first_local_chunk").unwrap());
}

#[derive(Clone, Copy)]
#[repr(C)]
struct View {
    ptr: u64,
    len: u64,
}
unsafe extern "C" {
    fn prodex_mojo_runtime_doctor_marker_known_v1(abi: i64, marker: u64, output: u64) -> i64;
    fn prodex_mojo_runtime_doctor_marker_semantics_v2(abi: i64, marker: u64, output: u64) -> i64;
    fn prodex_mojo_runtime_doctor_route_health_groups_v1(
        abi: i64,
        profiles: u64,
        routes: u64,
        event_flags: u64,
        count: i64,
        representative_indices: u64,
        event_counts: u64,
        latest_event_indices: u64,
        profile_row_indices: u64,
        output_count: u64,
    ) -> i64;
}

#[test]
fn marker_semantics_abi_tags_all_failure_classes() {
    for (marker, expected_class) in [
        ("websocket_connect_overflow_rejected", 1_i64),
        ("profile_auth_proactive_sync_failed", 2),
        ("compact_pressure_shed", 3),
        ("continuation_journal_queue_backpressure", 4),
        ("quota_critical_floor_before_send", 5),
        ("local_rewrite_gemini_live_sidecar_session_error", 6),
    ] {
        let view = View {
            ptr: marker.as_ptr() as u64,
            len: marker.len() as u64,
        };
        let mut output = [i64::MIN; 4];
        let code = unsafe {
            prodex_mojo_runtime_doctor_marker_semantics_v2(
                2,
                &view as *const View as u64,
                output.as_mut_ptr() as u64,
            )
        };
        assert_eq!(code, 0, "marker={marker}");
        assert_eq!(output[3], expected_class, "marker={marker}");
    }
}

#[test]
fn long_marker_support_does_not_accept_invalid_utf8_or_abi() {
    for length in [1, 256, 257, 4096] {
        let mut bytes = vec![b'x'; length];
        bytes[length - 1] = 0xff;
        let view = View {
            ptr: bytes.as_ptr() as u64,
            len: bytes.len() as u64,
        };
        let functions: [(unsafe extern "C" fn(i64, u64, u64) -> i64, i64); 2] = [
            (prodex_mojo_runtime_doctor_marker_known_v1, 1),
            (prodex_mojo_runtime_doctor_marker_semantics_v2, 2),
        ];
        for (function, abi_version) in functions {
            let mut output = [77_i64; 4];
            let code = unsafe {
                function(
                    abi_version,
                    &view as *const View as u64,
                    output.as_mut_ptr() as u64,
                )
            };
            assert_eq!(code, 2);
            assert_eq!(output, [77; 4]);
            let code = unsafe {
                function(
                    abi_version + 8,
                    &view as *const View as u64,
                    output.as_mut_ptr() as u64,
                )
            };
            assert_eq!(code, 1);
            assert_eq!(output, [77; 4]);
        }
    }
}

#[test]
fn route_health_groups_abi_merges_latest_rows_and_orders_by_event_pressure() {
    let inputs = [
        ("beta", "responses", 1_i64),
        ("alpha", "responses", 1),
        ("alpha", "compact", 0),
        ("beta", "responses", 1),
        ("alpha", "responses", 0),
        ("gamma", "standard", 1),
        ("alpha", "responses", 1),
    ];
    let profiles = inputs
        .iter()
        .map(|(profile, _, _)| View {
            ptr: profile.as_ptr() as u64,
            len: profile.len() as u64,
        })
        .collect::<Vec<_>>();
    let routes = inputs
        .iter()
        .map(|(_, route, _)| View {
            ptr: route.as_ptr() as u64,
            len: route.len() as u64,
        })
        .collect::<Vec<_>>();
    let flags = inputs.map(|(_, _, is_event)| is_event);
    let mut representatives = [i64::MIN; 7];
    let mut event_counts = [i64::MIN; 7];
    let mut latest_events = [i64::MIN; 7];
    let mut profile_rows = [i64::MIN; 7];
    let mut output_count = -1_i64;
    let status = unsafe {
        prodex_mojo_runtime_doctor_route_health_groups_v1(
            1,
            profiles.as_ptr() as u64,
            routes.as_ptr() as u64,
            flags.as_ptr() as u64,
            inputs.len() as i64,
            representatives.as_mut_ptr() as u64,
            event_counts.as_mut_ptr() as u64,
            latest_events.as_mut_ptr() as u64,
            profile_rows.as_mut_ptr() as u64,
            &mut output_count as *mut i64 as u64,
        )
    };
    assert_eq!(status, 0);
    assert_eq!(output_count, 4);
    assert_eq!(&representatives[..4], &[1, 0, 5, 2]);
    assert_eq!(&event_counts[..4], &[2, 2, 1, 0]);
    assert_eq!(&latest_events[..4], &[6, 3, 5, -1]);
    assert_eq!(&profile_rows[..4], &[4, -1, -1, 2]);

    let mut invalid_flags = flags;
    invalid_flags[0] = 2;
    output_count = 91;
    assert_eq!(
        unsafe {
            prodex_mojo_runtime_doctor_route_health_groups_v1(
                1,
                profiles.as_ptr() as u64,
                routes.as_ptr() as u64,
                invalid_flags.as_ptr() as u64,
                inputs.len() as i64,
                representatives.as_mut_ptr() as u64,
                event_counts.as_mut_ptr() as u64,
                latest_events.as_mut_ptr() as u64,
                profile_rows.as_mut_ptr() as u64,
                &mut output_count as *mut i64 as u64,
            )
        },
        1
    );
    assert_eq!(output_count, 0);
}

#[test]
fn route_health_groups_sorting_moves_late_high_pressure_group_across_two_predecessors() {
    let inputs = [
        ("alpha", "responses", 1_i64),
        ("bravo", "responses", 1),
        ("bravo", "responses", 1),
        ("charlie", "responses", 1),
        ("charlie", "responses", 1),
        ("charlie", "responses", 1),
    ];
    let profiles = inputs
        .iter()
        .map(|(profile, _, _)| View {
            ptr: profile.as_ptr() as u64,
            len: profile.len() as u64,
        })
        .collect::<Vec<_>>();
    let routes = inputs
        .iter()
        .map(|(_, route, _)| View {
            ptr: route.as_ptr() as u64,
            len: route.len() as u64,
        })
        .collect::<Vec<_>>();
    let flags = inputs.map(|(_, _, is_event)| is_event);
    let mut representatives = [-1_i64; 6];
    let mut counts = [-1_i64; 6];
    let mut latest = [-1_i64; 6];
    let mut profile_rows = [-1_i64; 6];
    let mut output_count = -1_i64;
    let status = unsafe {
        prodex_mojo_runtime_doctor_route_health_groups_v1(
            1,
            profiles.as_ptr() as u64,
            routes.as_ptr() as u64,
            flags.as_ptr() as u64,
            inputs.len() as i64,
            representatives.as_mut_ptr() as u64,
            counts.as_mut_ptr() as u64,
            latest.as_mut_ptr() as u64,
            profile_rows.as_mut_ptr() as u64,
            &mut output_count as *mut i64 as u64,
        )
    };
    assert_eq!(status, 0);
    assert_eq!(output_count, 3);
    assert_eq!(&representatives[..3], &[3, 1, 0]);
    assert_eq!(&counts[..3], &[3, 2, 1]);
    assert_eq!(&latest[..3], &[5, 2, 0]);
}
