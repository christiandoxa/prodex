mod model_capacity;
pub use model_capacity::{
    OpenAiModelCapacityInput, OpenAiModelCapacityObservation, OpenAiModelCapacityObservedInput,
    OpenAiModelCapacityPlan, luna_reserve_identifier, openai_model_capacity_plan,
    openai_model_capacity_plan_with_observations, openai_model_kind,
};
mod capacity;
pub use capacity::{quota_capacity_batch, quota_capacity_for_input};
pub const QUOTA_CAPACITY_BATCH_MAX_COUNT: usize = 256;

pub const QUOTA_CAPACITY_LANE_MAIN: i64 = 0;
pub const QUOTA_CAPACITY_LANE_MODEL_SPECIFIC: i64 = 1;
pub const QUOTA_CAPACITY_LANE_UNKNOWN_ADDITIONAL: i64 = 2;

pub const QUOTA_MODEL_KIND_NONE: i64 = 0;
pub const QUOTA_MODEL_KIND_LUNA: i64 = 1;
pub const QUOTA_MODEL_KIND_RETIRED_SPARK: i64 = 2;
pub const QUOTA_MODEL_KIND_OTHER: i64 = 3;

pub const QUOTA_MODEL_PAIR_NONE: i64 = 0;
pub const QUOTA_MODEL_PAIR_REGULAR: i64 = 1;
pub const QUOTA_MODEL_PAIR_RESERVE: i64 = 2;
pub const QUOTA_MODEL_PAIR_DEFAULT: i64 = 3;

/// Shape of an admission field preserved from the upstream quota payload.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaAdmissionValue {
    Missing = 0,
    Null = 1,
    True = 2,
    False = 3,
    Other = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaCapacityInput {
    pub lane: i64,
    pub pair_allowed: Option<bool>,
    pub outer_allowed: Option<bool>,
    pub pair_limit_reached: Option<bool>,
    pub outer_limit_reached: Option<bool>,
    pub rate_limit_reached_type: QuotaAdmissionValue,
    pub camel_rate_limit_reached_type: QuotaAdmissionValue,
    pub spend_control_reached: QuotaAdmissionValue,
    pub camel_spend_control_reached: QuotaAdmissionValue,
    pub ordinary_usage_allowed: QuotaAdmissionValue,
    pub five_hour_used_percent: i64,
    pub five_hour_has_value: bool,
    pub five_hour_reset_at: i64,
    pub weekly_used_percent: i64,
    pub weekly_has_value: bool,
    pub weekly_reset_at: i64,
    pub primary_used_percent: i64,
    pub primary_has_value: bool,
    pub secondary_used_percent: i64,
    pub secondary_has_value: bool,
    pub scale_bps: i64,
    pub now: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaCapacityOutput {
    pub lane: i64,
    pub five_hour_remaining: i64,
    pub weekly_remaining: i64,
    pub five_hour_status: i64,
    pub weekly_status: i64,
    pub pressure_band: i64,
    pub admission_allowed: bool,
    pub pair_ready: bool,
    pub any_window_exhausted: bool,
    pub usable: bool,
    pub routing_eligible: bool,
    pub reserve_floor: i64,
    pub five_hour_pressure: i64,
    pub weekly_pressure: i64,
    pub total_pressure: i64,
}

pub fn quota_window_pressure(
    remaining_percent: i64,
    reset_at: i64,
    now: i64,
) -> Result<i64, crate::MojoError> {
    if !(0..=100).contains(&remaining_percent) {
        return Err(crate::MojoError::InvalidInput);
    }
    Ok(capacity::window_pressure(
        Some(remaining_percent),
        reset_at,
        now,
    ))
}

pub fn remaining_percent(used_percent: Option<i64>) -> i64 {
    used_percent.map_or(0, |used| 100 - used.clamp(0, 100))
}

pub fn window_status(remaining_percent: i64, has_window: bool) -> i64 {
    if !has_window {
        return 4;
    }
    match remaining_percent {
        0 => 3,
        ..=5 => 2,
        6..=15 => 1,
        _ => 0,
    }
}

pub fn pressure_band(five_hour_status: i64, weekly_status: i64) -> i64 {
    let band = |status| if (0..=3).contains(&status) { status } else { 4 };
    band(five_hour_status).max(band(weekly_status))
}

#[cfg(all(test, feature = "mojo-quota"))]
mod tests;
