use super::*;

#[test]
fn summary_input_bound_is_validated_by_mojo() {
    let mut summary = RuntimeDoctorSummaryPlanInput::default();
    summary.marker_counts[RUNTIME_DOCTOR_SUMMARY_MARKER_COUNT - 1] =
        RUNTIME_DOCTOR_PLAN_MAX_COUNT + 1;
    assert!(matches!(
        runtime_doctor_summary_plan(summary),
        Err(MojoError::InvalidInput)
    ));
}

#[test]
fn summary_plan_self_test_passes() {
    assert!(runtime_doctor_summary_plan_self_test());
}
