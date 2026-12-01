use super::{
    QUOTA_CAPACITY_BATCH_MAX_COUNT, QUOTA_CAPACITY_LANE_MAIN, QUOTA_CAPACITY_LANE_MODEL_SPECIFIC,
    QUOTA_CAPACITY_LANE_UNKNOWN_ADDITIONAL, QuotaAdmissionValue, QuotaCapacityInput,
    QuotaCapacityOutput, remaining_percent, window_status,
};

pub fn quota_capacity_batch(
    inputs: &[QuotaCapacityInput],
    route_kind: i64,
) -> Result<Vec<QuotaCapacityOutput>, crate::MojoError> {
    if inputs.len() > QUOTA_CAPACITY_BATCH_MAX_COUNT || !(0..=3).contains(&route_kind) {
        return Err(crate::MojoError::InvalidInput);
    }
    inputs
        .iter()
        .map(|input| quota_capacity_for_input(input, route_kind))
        .collect()
}

pub fn quota_capacity_for_input(
    input: &QuotaCapacityInput,
    route_kind: i64,
) -> Result<QuotaCapacityOutput, crate::MojoError> {
    if !(0..=3).contains(&route_kind)
        || !(QUOTA_CAPACITY_LANE_MAIN..=QUOTA_CAPACITY_LANE_UNKNOWN_ADDITIONAL)
            .contains(&input.lane)
        || input.scale_bps < 0
    {
        return Err(crate::MojoError::InvalidInput);
    }
    Ok(capacity(input, matches!(route_kind, 0 | 2)))
}

fn capacity(input: &QuotaCapacityInput, main_route: bool) -> QuotaCapacityOutput {
    let five_hour = input
        .five_hour_has_value
        .then(|| remaining_percent(Some(input.five_hour_used_percent)));
    let weekly = input
        .weekly_has_value
        .then(|| remaining_percent(Some(input.weekly_used_percent)));
    let five_hour_remaining = five_hour.unwrap_or_default();
    let weekly_remaining = weekly.unwrap_or_default();
    let five_hour_pressure = window_pressure(five_hour, input.five_hour_reset_at, input.now);
    let weekly_pressure = window_pressure(weekly, input.weekly_reset_at, input.now);
    let pressure_band = match (five_hour, weekly, main_route) {
        (None, None, _) => 4,
        (five_hour, weekly, true) => window_band(five_hour, 10, 5).max(window_band(weekly, 20, 10)),
        (five_hour, weekly, false) => window_band(five_hour, 5, 3).max(window_band(weekly, 10, 5)),
    };
    let reserve_bias: i64 = match pressure_band {
        1 => 250_000,
        2 => 1_000_000,
        3 | 4 => i64::MAX / 4,
        _ => 0,
    };
    let weekly_weight = if main_route { 10 } else { 8 };
    let total_pressure = reserve_bias
        .saturating_add(weekly_pressure.saturating_mul(weekly_weight))
        .saturating_add(five_hour_pressure);

    let admission_allowed = admission_allowed(input);
    let pair_ready =
        (five_hour.is_some() || weekly.is_some()) && five_hour != Some(0) && weekly != Some(0);
    let usable = admission_allowed && pair_ready;

    QuotaCapacityOutput {
        lane: input.lane,
        five_hour_remaining,
        weekly_remaining,
        five_hour_status: window_status(five_hour_remaining, five_hour.is_some()),
        weekly_status: window_status(weekly_remaining, weekly.is_some()),
        pressure_band,
        admission_allowed,
        pair_ready,
        any_window_exhausted: (input.primary_has_value && input.primary_used_percent >= 100)
            || (input.secondary_has_value && input.secondary_used_percent >= 100),
        usable,
        routing_eligible: usable
            && matches!(
                input.lane,
                QUOTA_CAPACITY_LANE_MAIN | QUOTA_CAPACITY_LANE_MODEL_SPECIFIC
            ),
        reserve_floor: five_hour_remaining.min(weekly_remaining),
        five_hour_pressure: scale_pressure(five_hour_pressure, input.scale_bps),
        weekly_pressure: scale_pressure(weekly_pressure, input.scale_bps),
        total_pressure: scale_pressure(total_pressure, input.scale_bps),
    }
}

fn admission_allowed(input: &QuotaCapacityInput) -> bool {
    use QuotaAdmissionValue::{Missing, Null, True};

    input.pair_allowed != Some(false)
        && input.outer_allowed != Some(false)
        && input.pair_limit_reached != Some(true)
        && input.outer_limit_reached != Some(true)
        && matches!(input.rate_limit_reached_type, Missing | Null)
        && matches!(input.camel_rate_limit_reached_type, Missing | Null)
        && input.spend_control_reached != True
        && input.camel_spend_control_reached != True
        && matches!(input.ordinary_usage_allowed, Missing | True)
}

pub(super) fn window_pressure(remaining: Option<i64>, reset_at: i64, now: i64) -> i64 {
    let Some(remaining) = remaining else {
        return i64::MAX;
    };
    let seconds_until_reset = if reset_at == i64::MAX {
        i64::MAX
    } else {
        reset_at.saturating_sub(now).max(0)
    };
    seconds_until_reset.saturating_mul(1_000) / remaining.max(1)
}

fn window_band(remaining: Option<i64>, thin: i64, critical: i64) -> i64 {
    match remaining {
        None => 0,
        Some(0) => 3,
        Some(remaining) if remaining <= critical => 2,
        Some(remaining) => i64::from(remaining <= thin),
    }
}

fn scale_pressure(pressure: i64, scale_bps: i64) -> i64 {
    if pressure == i64::MAX {
        return i64::MAX;
    }
    pressure.saturating_mul(scale_bps) / 10_000
}
