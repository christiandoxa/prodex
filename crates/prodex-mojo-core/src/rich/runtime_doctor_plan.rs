use super::runtime_doctor_constants::*;
use super::{ensure_rich_abi, mojo_mut_pointer_address, mojo_pointer_address};
use crate::MojoError;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeDoctorSummaryPlanInput {
    pub marker_counts: [i64; RUNTIME_DOCTOR_SUMMARY_MARKER_COUNT],
    pub line_count: i64,
    pub pointer_exists: i64,
    pub log_exists: i64,
    pub stale_persisted_usage_snapshots: i64,
    pub orphan_managed_dirs: i64,
    pub startup_audit_risk: i64,
    pub persisted_dead_continuations: i64,
    pub suspect_continuations: i64,
    pub degraded_routes: i64,
    pub runtime_broker_mismatch: i64,
    pub prodex_binary_mismatch: i64,
    pub persisted_quota_snapshot_risk: i64,
}

impl Default for RuntimeDoctorSummaryPlanInput {
    fn default() -> Self {
        Self {
            marker_counts: [0; RUNTIME_DOCTOR_SUMMARY_MARKER_COUNT],
            line_count: 0,
            pointer_exists: 0,
            log_exists: 0,
            stale_persisted_usage_snapshots: 0,
            orphan_managed_dirs: 0,
            startup_audit_risk: 0,
            persisted_dead_continuations: 0,
            suspect_continuations: 0,
            degraded_routes: 0,
            runtime_broker_mismatch: 0,
            prodex_binary_mismatch: 0,
            persisted_quota_snapshot_risk: 0,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RuntimeDoctorSummaryPlan {
    pub abi_version: i64,
    pub selection_pressure: i64,
    pub transport_pressure: i64,
    pub persistence_pressure: i64,
    pub quota_freshness_pressure: i64,
    pub startup_audit_pressure: i64,
    pub diagnosis_kind: i64,
}

const _: () = {
    assert!(std::mem::size_of::<RuntimeDoctorSummaryPlanInput>() == 140 * 8);
    assert!(std::mem::size_of::<RuntimeDoctorSummaryPlan>() == 7 * 8);
};

unsafe extern "C" {
    fn prodex_mojo_rich_runtime_doctor_summary_plan_v1(
        abi_version: i64,
        input: u64,
        output: u64,
    ) -> i64;
}

fn summary_plan_status_error(status: i64) -> MojoError {
    match status {
        1 => MojoError::InvalidInput,
        4 => MojoError::AbiMismatch,
        _ => MojoError::InvalidOutput,
    }
}

fn summary_plan_output_is_valid(output: &RuntimeDoctorSummaryPlan) -> bool {
    output.abi_version == RUNTIME_DOCTOR_SUMMARY_PLAN_ABI_VERSION
        && (RUNTIME_DOCTOR_PRESSURE_LOW..=RUNTIME_DOCTOR_PRESSURE_STALE_RISK)
            .contains(&output.selection_pressure)
        && (RUNTIME_DOCTOR_PRESSURE_LOW..=RUNTIME_DOCTOR_PRESSURE_STALE_RISK)
            .contains(&output.transport_pressure)
        && (RUNTIME_DOCTOR_PRESSURE_LOW..=RUNTIME_DOCTOR_PRESSURE_STALE_RISK)
            .contains(&output.persistence_pressure)
        && (RUNTIME_DOCTOR_PRESSURE_LOW..=RUNTIME_DOCTOR_PRESSURE_STALE_RISK)
            .contains(&output.quota_freshness_pressure)
        && (RUNTIME_DOCTOR_PRESSURE_LOW..=RUNTIME_DOCTOR_PRESSURE_STALE_RISK)
            .contains(&output.startup_audit_pressure)
        && (RUNTIME_DOCTOR_DIAGNOSIS_NONE..=RUNTIME_DOCTOR_DIAGNOSIS_NO_RECENT_FAILURE)
            .contains(&output.diagnosis_kind)
}

/// Run the bounded sanitized runtime-doctor summary and diagnosis kernel.
pub fn runtime_doctor_summary_plan(
    input: RuntimeDoctorSummaryPlanInput,
) -> Result<RuntimeDoctorSummaryPlan, MojoError> {
    ensure_rich_abi()?;
    let mut output = RuntimeDoctorSummaryPlan::default();
    let status = unsafe {
        prodex_mojo_rich_runtime_doctor_summary_plan_v1(
            RUNTIME_DOCTOR_SUMMARY_PLAN_ABI_VERSION,
            mojo_pointer_address(&input),
            mojo_mut_pointer_address(&mut output),
        )
    };
    if status != 0 {
        return Err(summary_plan_status_error(status));
    }
    summary_plan_output_is_valid(&output)
        .then_some(output)
        .ok_or(MojoError::InvalidOutput)
}

pub fn runtime_doctor_summary_plan_self_test() -> bool {
    let mut input = RuntimeDoctorSummaryPlanInput {
        pointer_exists: 1,
        log_exists: 1,
        line_count: 1,
        ..RuntimeDoctorSummaryPlanInput::default()
    };
    input.marker_counts[1] = 1;
    input.marker_counts[84] = 1;
    runtime_doctor_summary_plan(input).is_ok_and(|plan| {
        plan.selection_pressure == RUNTIME_DOCTOR_PRESSURE_ELEVATED
            && plan.diagnosis_kind == RUNTIME_DOCTOR_DIAGNOSIS_LANE_PRESSURE
    })
}

#[cfg(test)]
#[path = "runtime_doctor_plan/tests.rs"]
mod tests;
