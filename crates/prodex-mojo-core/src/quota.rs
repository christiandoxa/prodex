mod model_capacity;
pub use model_capacity::{
    OpenAiModelCapacityInput, OpenAiModelCapacityObservation, OpenAiModelCapacityObservedInput,
    OpenAiModelCapacityPlan, luna_reserve_identifier, openai_model_capacity_plan,
    openai_model_capacity_plan_with_observations, openai_model_kind,
};
pub const QUOTA_MODEL_KIND_NONE: i64 = 0;
pub const QUOTA_MODEL_KIND_LUNA: i64 = 1;
pub const QUOTA_MODEL_KIND_RETIRED_SPARK: i64 = 2;
pub const QUOTA_MODEL_KIND_OTHER: i64 = 3;

pub const QUOTA_MODEL_PAIR_NONE: i64 = 0;
pub const QUOTA_MODEL_PAIR_REGULAR: i64 = 1;
pub const QUOTA_MODEL_PAIR_RESERVE: i64 = 2;
pub const QUOTA_MODEL_PAIR_DEFAULT: i64 = 3;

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
