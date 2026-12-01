use super::*;

fn input() -> RuntimeDoctorBindingDisplayInput<'static> {
    RuntimeDoctorBindingDisplayInput {
        active_profile: None,
        profile_count: 0,
        selected_profiles: 0,
        sources: [RuntimeDoctorBindingDisplaySource::default(); 4],
    }
}

#[test]
fn binding_display_preserves_defaults_and_full_unsigned_counts() {
    let empty = "r=0 s=0 t=0 sid=0 total=0 profiles=0 top=-";
    assert_eq!(
        runtime_doctor_binding_display(input()).unwrap(),
        format!(
            "active=- profiles=0 selected=0 | state {empty} | runtime {empty} | journal {empty} | merged {empty} | missing=0"
        )
    );
    let max = u64::MAX;
    let source = RuntimeDoctorBindingDisplaySource {
        response_bindings: max,
        session_bindings: max,
        turn_state_bindings: max,
        session_id_bindings: max,
        total_bindings: max,
        profile_count: max,
        missing_profile_bindings: max,
        top_profile: Some(("", max)),
    };
    assert_eq!(
        runtime_doctor_binding_display(RuntimeDoctorBindingDisplayInput {
            active_profile: Some("東京\nline"),
            profile_count: max,
            selected_profiles: max,
            sources: [
                source,
                Default::default(),
                Default::default(),
                Default::default()
            ],
        })
        .unwrap(),
        format!(
            "active=東京\nline profiles={max} selected={max} | state r={max} s={max} t={max} sid={max} total={max} profiles={max} top=={max} | runtime {empty} | journal {empty} | merged {empty} | missing={max}"
        )
    );
}

#[test]
fn binding_display_preserves_source_order_and_missing_count_aggregation() {
    let sources = [1_u64, 11, 21, 31].map(|count| RuntimeDoctorBindingDisplaySource {
        response_bindings: count,
        missing_profile_bindings: count + 6,
        top_profile: Some(("top", count + 7)),
        ..Default::default()
    });
    assert_eq!(
        runtime_doctor_binding_display(RuntimeDoctorBindingDisplayInput {
            active_profile: Some(""),
            sources,
            ..input()
        })
        .unwrap(),
        concat!(
            "active= profiles=0 selected=0",
            " | state r=1 s=0 t=0 sid=0 total=0 profiles=0 top=top=8",
            " | runtime r=11 s=0 t=0 sid=0 total=0 profiles=0 top=top=18",
            " | journal r=21 s=0 t=0 sid=0 total=0 profiles=0 top=top=28",
            " | merged r=31 s=0 t=0 sid=0 total=0 profiles=0 top=top=38 | missing=88",
        )
    );
}

#[test]
fn binding_display_preserves_unsigned_missing_count_at_overflow() {
    let sources =
        [u64::MAX, 2, 0, 0].map(
            |missing_profile_bindings| RuntimeDoctorBindingDisplaySource {
                missing_profile_bindings,
                ..Default::default()
            },
        );
    let text =
        runtime_doctor_binding_display(RuntimeDoctorBindingDisplayInput { sources, ..input() })
            .unwrap();
    assert!(text.ends_with(" | missing=1"));
}
