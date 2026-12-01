use super::runtime_doctor_constants::*;
use super::{ensure_rich_abi, mojo_mut_pointer_address, mojo_pointer_address};
use crate::MojoError;

/// Input for deterministic doctor command and profile-report selection.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RuntimeDoctorReportPlanInput {
    pub operation: i64,
    pub install: i64,
    pub quota: i64,
    pub runtime: i64,
    pub repair_import_auth_journals: i64,
    pub repair_session_index: i64,
    pub bundle: i64,
    pub json: i64,
    pub suggest_policy: i64,
    pub runtime_config_valid: i64,
    pub provider_kind: i64,
}

/// Mojo-selected report mode and ordered profile fields.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RuntimeDoctorReportPlan {
    pub abi_version: i64,
    pub mode: i64,
    pub include_runtime: i64,
    pub include_install: i64,
    pub include_quota: i64,
    pub include_suggestions: i64,
    pub field_count: i64,
    pub fields: [i64; 10],
}

const _: () = {
    assert!(std::mem::size_of::<RuntimeDoctorReportPlanInput>() == 11 * 8);
    assert!(std::mem::size_of::<RuntimeDoctorReportPlan>() == 17 * 8);
};

unsafe extern "C" {
    fn prodex_mojo_rich_runtime_doctor_report_plan_v1(
        abi_version: i64,
        input: u64,
        output: u64,
        fields: u64,
    ) -> i64;
}

fn status_error(status: i64) -> MojoError {
    match status {
        1 => MojoError::InvalidInput,
        4 => MojoError::AbiMismatch,
        _ => MojoError::InvalidOutput,
    }
}

fn runtime_doctor_report_plan_output_is_valid(output: &RuntimeDoctorReportPlan) -> bool {
    output.abi_version == RUNTIME_DOCTOR_REPORT_PLAN_ABI_VERSION
        && (RUNTIME_DOCTOR_REPORT_MODE_HUMAN..=RUNTIME_DOCTOR_REPORT_MODE_INSTALL_ONLY)
            .contains(&output.mode)
        && (0..=1).contains(&output.include_runtime)
        && (0..=1).contains(&output.include_install)
        && (0..=1).contains(&output.include_quota)
        && (0..=1).contains(&output.include_suggestions)
        && (0..=10).contains(&output.field_count)
        && output
            .fields
            .iter()
            .take(output.field_count as usize)
            .all(|field| {
                (RUNTIME_DOCTOR_REPORT_FIELD_CURRENT..=RUNTIME_DOCTOR_REPORT_FIELD_MIGRATION)
                    .contains(field)
            })
}

/// Run the Mojo-owned doctor command/profile report policy.
pub fn runtime_doctor_report_plan(
    input: RuntimeDoctorReportPlanInput,
) -> Result<RuntimeDoctorReportPlan, MojoError> {
    ensure_rich_abi()?;
    let mut output = RuntimeDoctorReportPlan::default();
    let mut fields = [-1_i64; 10];
    let status = unsafe {
        prodex_mojo_rich_runtime_doctor_report_plan_v1(
            RUNTIME_DOCTOR_REPORT_PLAN_ABI_VERSION,
            mojo_pointer_address(&input),
            mojo_mut_pointer_address(&mut output),
            mojo_mut_pointer_address(fields.as_mut_ptr()),
        )
    };
    if status != 0 {
        return Err(match status {
            1 => MojoError::InvalidInput,
            4 => MojoError::AbiMismatch,
            _ => MojoError::InvalidOutput,
        });
    }
    output.fields = fields;
    runtime_doctor_report_plan_output_is_valid(&output)
        .then_some(output)
        .ok_or(MojoError::InvalidOutput)
}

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

pub const RUNTIME_DOCTOR_STATE_PLAN_ABI_VERSION: i64 = 2;
pub const RUNTIME_DOCTOR_STATE_OP_QUOTA: i64 = 0;
pub const RUNTIME_DOCTOR_STATE_OP_SCORE: i64 = 1;
pub const RUNTIME_DOCTOR_STATE_OP_CIRCUIT: i64 = 2;
pub const RUNTIME_DOCTOR_STATE_ROUTE_RESPONSES: i64 = 0;
pub const RUNTIME_DOCTOR_STATE_ROUTE_WEBSOCKET: i64 = 1;
pub const RUNTIME_DOCTOR_STATE_ROUTE_COMPACT: i64 = 2;
pub const RUNTIME_DOCTOR_STATE_ROUTE_STANDARD: i64 = 3;
pub const RUNTIME_DOCTOR_STATE_STATUS_READY: i64 = 0;
pub const RUNTIME_DOCTOR_STATE_STATUS_THIN: i64 = 1;
pub const RUNTIME_DOCTOR_STATE_STATUS_CRITICAL: i64 = 2;
pub const RUNTIME_DOCTOR_STATE_STATUS_EXHAUSTED: i64 = 3;
pub const RUNTIME_DOCTOR_STATE_STATUS_UNKNOWN: i64 = 4;
pub const RUNTIME_DOCTOR_STATE_CIRCUIT_CLOSED: i64 = 0;
pub const RUNTIME_DOCTOR_STATE_CIRCUIT_HALF_OPEN: i64 = 1;
pub const RUNTIME_DOCTOR_STATE_CIRCUIT_OPEN: i64 = 2;
pub const RUNTIME_DOCTOR_ROUTE_FRESHNESS_MISSING: i64 = 0;
pub const RUNTIME_DOCTOR_ROUTE_FRESHNESS_FRESH: i64 = 1;
pub const RUNTIME_DOCTOR_ROUTE_FRESHNESS_STALE: i64 = 2;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RuntimeDoctorStatePlanInput {
    pub operation: i64,
    pub route_kind: i64,
    pub now: i64,
    pub checked_at: i64,
    pub five_hour_status: i64,
    pub five_hour_reset_at: i64,
    pub weekly_status: i64,
    pub weekly_reset_at: i64,
    pub stale_grace_seconds: i64,
    pub score: i64,
    pub updated_at: i64,
    pub decay_seconds: i64,
    pub circuit_until: i64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RuntimeDoctorStatePlan {
    pub abi_version: i64,
    pub freshness: i64,
    pub five_hour_status: i64,
    pub weekly_status: i64,
    pub route_band: i64,
    pub effective_score: i64,
    pub circuit_state: i64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RuntimeDoctorRoutePlanInput {
    pub route_kind: i64,
    pub now: i64,
    pub snapshot_present: i64,
    pub checked_at: i64,
    pub five_hour_status: i64,
    pub five_hour_reset_at: i64,
    pub weekly_status: i64,
    pub weekly_reset_at: i64,
    pub stale_grace_seconds: i64,
    pub health_score: i64,
    pub health_updated_at: i64,
    pub health_decay_seconds: i64,
    pub bad_pairing_score: i64,
    pub bad_pairing_updated_at: i64,
    pub bad_pairing_decay_seconds: i64,
    pub performance_score: i64,
    pub performance_updated_at: i64,
    pub performance_decay_seconds: i64,
    pub circuit_until: i64,
    pub route_transport_until: i64,
    pub profile_transport_until: i64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RuntimeDoctorRoutePlan {
    pub abi_version: i64,
    pub freshness: i64,
    pub quota_age_seconds: i64,
    pub five_hour_status: i64,
    pub weekly_status: i64,
    pub route_band: i64,
    pub circuit_state: i64,
    pub health_score: i64,
    pub bad_pairing_score: i64,
    pub performance_score: i64,
    pub transport_backoff_present: i64,
    pub transport_backoff_until: i64,
}

const _: () = {
    assert!(std::mem::size_of::<RuntimeDoctorStatePlanInput>() == 13 * 8);
    assert!(std::mem::size_of::<RuntimeDoctorStatePlan>() == 7 * 8);
    assert!(std::mem::size_of::<RuntimeDoctorRoutePlanInput>() == 21 * 8);
    assert!(std::mem::size_of::<RuntimeDoctorRoutePlan>() == 12 * 8);
};

unsafe extern "C" {
    fn prodex_mojo_rich_runtime_doctor_summary_plan_v1(
        abi_version: i64,
        input: u64,
        output: u64,
    ) -> i64;
    fn prodex_mojo_rich_runtime_doctor_state_plan_v2(
        abi_version: i64,
        input: u64,
        output: u64,
    ) -> i64;
    fn prodex_mojo_rich_runtime_doctor_route_plan_v1(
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

fn state_plan_output_is_valid(output: &RuntimeDoctorStatePlan) -> bool {
    output.abi_version == RUNTIME_DOCTOR_STATE_PLAN_ABI_VERSION
        && (RUNTIME_DOCTOR_STATE_STATUS_READY..=RUNTIME_DOCTOR_STATE_STATUS_UNKNOWN)
            .contains(&output.freshness)
        && (RUNTIME_DOCTOR_STATE_STATUS_READY..=RUNTIME_DOCTOR_STATE_STATUS_UNKNOWN)
            .contains(&output.five_hour_status)
        && (RUNTIME_DOCTOR_STATE_STATUS_READY..=RUNTIME_DOCTOR_STATE_STATUS_UNKNOWN)
            .contains(&output.weekly_status)
        && (RUNTIME_DOCTOR_STATE_STATUS_READY..=RUNTIME_DOCTOR_STATE_STATUS_UNKNOWN)
            .contains(&output.route_band)
        && output.effective_score >= 0
        && (RUNTIME_DOCTOR_STATE_CIRCUIT_CLOSED..=RUNTIME_DOCTOR_STATE_CIRCUIT_OPEN)
            .contains(&output.circuit_state)
}

/// Run the bounded runtime-doctor quota, decay, and circuit state kernel.
pub fn runtime_doctor_state_plan(
    input: RuntimeDoctorStatePlanInput,
) -> Result<RuntimeDoctorStatePlan, MojoError> {
    ensure_rich_abi()?;
    let mut output = RuntimeDoctorStatePlan::default();
    let status = unsafe {
        prodex_mojo_rich_runtime_doctor_state_plan_v2(
            RUNTIME_DOCTOR_STATE_PLAN_ABI_VERSION,
            mojo_pointer_address(&input),
            mojo_mut_pointer_address(&mut output),
        )
    };
    if status != 0 {
        return Err(summary_plan_status_error(status));
    }
    state_plan_output_is_valid(&output)
        .then_some(output)
        .ok_or(MojoError::InvalidOutput)
}

fn route_plan_output_is_valid(output: &RuntimeDoctorRoutePlan) -> bool {
    output.abi_version == 1
        && (RUNTIME_DOCTOR_ROUTE_FRESHNESS_MISSING..=RUNTIME_DOCTOR_ROUTE_FRESHNESS_STALE)
            .contains(&output.freshness)
        && (RUNTIME_DOCTOR_STATE_STATUS_READY..=RUNTIME_DOCTOR_STATE_STATUS_UNKNOWN)
            .contains(&output.five_hour_status)
        && (RUNTIME_DOCTOR_STATE_STATUS_READY..=RUNTIME_DOCTOR_STATE_STATUS_UNKNOWN)
            .contains(&output.weekly_status)
        && (RUNTIME_DOCTOR_STATE_STATUS_READY..=RUNTIME_DOCTOR_STATE_STATUS_UNKNOWN)
            .contains(&output.route_band)
        && (RUNTIME_DOCTOR_STATE_CIRCUIT_CLOSED..=RUNTIME_DOCTOR_STATE_CIRCUIT_OPEN)
            .contains(&output.circuit_state)
        && output.health_score >= 0
        && output.bad_pairing_score >= 0
        && output.performance_score >= 0
        && matches!(output.transport_backoff_present, 0 | 1)
}

pub fn runtime_doctor_route_plan(
    input: RuntimeDoctorRoutePlanInput,
) -> Result<RuntimeDoctorRoutePlan, MojoError> {
    ensure_rich_abi()?;
    let mut output = RuntimeDoctorRoutePlan::default();
    let status = unsafe {
        prodex_mojo_rich_runtime_doctor_route_plan_v1(
            1,
            mojo_pointer_address(&input),
            mojo_mut_pointer_address(&mut output),
        )
    };
    if status != 0 {
        return Err(summary_plan_status_error(status));
    }
    route_plan_output_is_valid(&output)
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

pub fn runtime_doctor_state_plan_self_test() -> bool {
    let quota = runtime_doctor_state_plan(RuntimeDoctorStatePlanInput {
        operation: RUNTIME_DOCTOR_STATE_OP_QUOTA,
        route_kind: RUNTIME_DOCTOR_STATE_ROUTE_RESPONSES,
        now: 100,
        checked_at: 90,
        five_hour_status: RUNTIME_DOCTOR_STATE_STATUS_READY,
        five_hour_reset_at: i64::MAX,
        weekly_status: RUNTIME_DOCTOR_STATE_STATUS_THIN,
        weekly_reset_at: i64::MAX,
        stale_grace_seconds: 300,
        ..RuntimeDoctorStatePlanInput::default()
    })
    .is_ok_and(|plan| {
        plan.freshness == RUNTIME_DOCTOR_STATE_STATUS_READY
            && plan.route_band == RUNTIME_DOCTOR_STATE_STATUS_THIN
    });
    let score = runtime_doctor_state_plan(RuntimeDoctorStatePlanInput {
        operation: RUNTIME_DOCTOR_STATE_OP_SCORE,
        now: 110,
        updated_at: 100,
        score: 5,
        decay_seconds: 5,
        ..RuntimeDoctorStatePlanInput::default()
    })
    .is_ok_and(|plan| plan.effective_score == 3);
    quota && score
}

#[cfg(test)]
#[path = "runtime_doctor_plan/tests.rs"]
mod tests;
