use super::*;

#[test]
fn input_contracts_are_validated_by_mojo() {
    let mut summary = RuntimeDoctorSummaryPlanInput::default();
    summary.marker_counts[RUNTIME_DOCTOR_SUMMARY_MARKER_COUNT - 1] =
        RUNTIME_DOCTOR_PLAN_MAX_COUNT + 1;
    assert!(matches!(
        runtime_doctor_summary_plan(summary),
        Err(MojoError::InvalidInput)
    ));

    let state = RuntimeDoctorStatePlanInput {
        operation: RUNTIME_DOCTOR_STATE_OP_CIRCUIT + 1,
        ..RuntimeDoctorStatePlanInput::default()
    };
    assert!(matches!(
        runtime_doctor_state_plan(state),
        Err(MojoError::InvalidInput)
    ));

    let route = RuntimeDoctorRoutePlanInput {
        health_decay_seconds: 0,
        ..RuntimeDoctorRoutePlanInput::default()
    };
    assert!(matches!(
        runtime_doctor_route_plan(route),
        Err(MojoError::InvalidInput)
    ));
}

#[test]
fn summary_and_state_plan_self_tests_pass() {
    assert!(runtime_doctor_summary_plan_self_test());
    assert!(runtime_doctor_state_plan_self_test());
}
