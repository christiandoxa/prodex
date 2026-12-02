use super::{QuotaRouteScoreInput, QuotaScore, QuotaScoreInput, RUNTIME_QUOTA_SCORE_MAX_COUNT};
use crate::KernelError;

pub fn pressure_band_for_route(
    five_hour: Option<(i64, i64)>,
    weekly: Option<(i64, i64)>,
    route_kind: i64,
) -> Result<i64, KernelError> {
    if five_hour.is_some_and(|(_, present)| !matches!(present, 0 | 1))
        || weekly.is_some_and(|(_, present)| !matches!(present, 0 | 1))
        || !(0..=3).contains(&route_kind)
    {
        return Err(KernelError::InvalidInput);
    }
    let observed = |window: Option<(i64, i64)>| {
        window.and_then(|(remaining, present)| (present == 1).then_some(remaining))
    };
    Ok(pressure_band(
        observed(five_hour),
        observed(weekly),
        matches!(route_kind, 0 | 2),
    ))
}

fn pressure_band(five_hour: Option<i64>, weekly: Option<i64>, main_route: bool) -> i64 {
    let window_band = |remaining, thin, critical| match remaining {
        None => 0,
        Some(0) => 3,
        Some(remaining) if remaining <= critical => 2,
        Some(remaining) => i64::from(remaining <= thin),
    };
    match (five_hour, weekly, main_route) {
        (None, None, _) => 4,
        (five_hour, weekly, true) => window_band(five_hour, 10, 5).max(window_band(weekly, 20, 10)),
        (five_hour, weekly, false) => window_band(five_hour, 5, 3).max(window_band(weekly, 10, 5)),
    }
}

pub fn quota_score_batch(
    inputs: &[QuotaScoreInput],
    route_kind: i64,
) -> Result<Vec<QuotaScore>, KernelError> {
    if inputs.len() > RUNTIME_QUOTA_SCORE_MAX_COUNT || !(0..=3).contains(&route_kind) {
        return Err(KernelError::InvalidInput);
    }
    let main_route = matches!(route_kind, 0 | 2);
    inputs
        .iter()
        .map(|input| {
            if !valid_window(input.five_hour_remaining, input.five_hour_pressure)
                || !valid_window(input.weekly_remaining, input.weekly_pressure)
            {
                return Err(KernelError::InvalidInput);
            }
            let band = pressure_band(
                input
                    .five_hour_has_value
                    .then_some(input.five_hour_remaining),
                input.weekly_has_value.then_some(input.weekly_remaining),
                main_route,
            );
            Ok(score(*input, band, main_route))
        })
        .collect()
}

/// Resolve route-aware scores with plan scaling and a required pair of observations.
pub fn quota_route_score_batch(
    inputs: &[QuotaRouteScoreInput],
    route_kind: i64,
) -> Result<Vec<QuotaScore>, KernelError> {
    if inputs.len() > RUNTIME_QUOTA_SCORE_MAX_COUNT || !(0..=3).contains(&route_kind) {
        return Err(KernelError::InvalidInput);
    }
    let main_route = matches!(route_kind, 0 | 2);
    inputs
        .iter()
        .map(|input| {
            if input.scale_bps < 0
                || !valid_window(input.five_hour_remaining, input.five_hour_pressure)
                || !valid_window(input.weekly_remaining, input.weekly_pressure)
            {
                return Err(KernelError::InvalidInput);
            }
            let band = if input.five_hour_has_value && input.weekly_has_value {
                pressure_band(
                    Some(input.five_hour_remaining),
                    Some(input.weekly_remaining),
                    main_route,
                )
            } else {
                4
            };
            let windows = QuotaScoreInput {
                weekly_pressure: scale_pressure(input.weekly_pressure, input.scale_bps),
                five_hour_pressure: scale_pressure(input.five_hour_pressure, input.scale_bps),
                weekly_remaining: input.weekly_remaining,
                five_hour_remaining: input.five_hour_remaining,
                weekly_has_value: input.weekly_has_value,
                five_hour_has_value: input.five_hour_has_value,
                weekly_reset_at: input.weekly_reset_at,
                five_hour_reset_at: input.five_hour_reset_at,
            };
            Ok(score(windows, band, main_route))
        })
        .collect()
}

fn valid_window(remaining: i64, pressure: i64) -> bool {
    (0..=100).contains(&remaining) && pressure >= 0
}

fn scale_pressure(pressure: i64, scale_bps: i64) -> i64 {
    if pressure == i64::MAX {
        return i64::MAX;
    }
    pressure.saturating_mul(scale_bps) / 10_000
}

fn score(input: QuotaScoreInput, pressure_band: i64, main_route: bool) -> QuotaScore {
    let reserve_bias: i64 = match pressure_band {
        1 => 250_000,
        2 => 1_000_000,
        3 | 4 => i64::MAX / 4,
        _ => 0,
    };
    let weekly_weight = if main_route { 10 } else { 8 };
    let total_pressure = reserve_bias
        .saturating_add(input.weekly_pressure.saturating_mul(weekly_weight))
        .saturating_add(input.five_hour_pressure);
    QuotaScore {
        pressure_band,
        total_pressure,
        weekly_pressure: input.weekly_pressure,
        five_hour_pressure: input.five_hour_pressure,
        reserve_floor: input.weekly_remaining.min(input.five_hour_remaining),
        weekly_remaining: input.weekly_remaining,
        five_hour_remaining: input.five_hour_remaining,
        weekly_reset_at: input.weekly_reset_at,
        five_hour_reset_at: input.five_hour_reset_at,
    }
}
