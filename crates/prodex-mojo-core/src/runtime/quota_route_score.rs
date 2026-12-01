use super::{QuotaRouteScoreInput, QuotaScore, QuotaScoreInput, RUNTIME_QUOTA_SCORE_MAX_COUNT};
use crate::MojoError;

mod probe_order;
pub use probe_order::{QuotaProbeOrderInput, QuotaProbeOrderPlan, quota_probe_order};

const RUNTIME_QUOTA_SUMMARY_SORT_KEY_ABI_VERSION: i64 = 1;
const RUNTIME_QUOTA_SUMMARY_SORT_KEY_FIELD_COUNT: usize = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaSummarySortKeyInput {
    pub route_band: i64,
    pub weekly_status: i64,
    pub five_hour_status: i64,
    pub weekly_remaining: i64,
    pub five_hour_remaining: i64,
    pub weekly_reset_at: i64,
    pub five_hour_reset_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaSummarySortKey {
    pub route_band: i64,
    pub route_band_rank: i64,
    pub weekly_status_rank: i64,
    pub five_hour_status_rank: i64,
    pub reserve_floor: i64,
    pub weekly_remaining: i64,
    pub five_hour_remaining: i64,
    pub weekly_reset_at: i64,
    pub five_hour_reset_at: i64,
}

unsafe extern "C" {
    fn prodex_runtime_quota_summary_sort_key_v1(
        abi_version: i64,
        route_band: i64,
        weekly_status: i64,
        five_hour_status: i64,
        weekly_remaining: i64,
        five_hour_remaining: i64,
        weekly_reset_at: i64,
        five_hour_reset_at: i64,
        output_address: *mut i64,
    ) -> i64;
}

pub fn quota_summary_sort_key(
    input: QuotaSummarySortKeyInput,
) -> Result<QuotaSummarySortKey, crate::MojoError> {
    if !(0..=4).contains(&input.route_band)
        || !(0..=4).contains(&input.weekly_status)
        || !(0..=4).contains(&input.five_hour_status)
        || !(0..=100).contains(&input.weekly_remaining)
        || !(0..=100).contains(&input.five_hour_remaining)
    {
        return Err(crate::MojoError::InvalidInput);
    }
    let mut output = [0_i64; RUNTIME_QUOTA_SUMMARY_SORT_KEY_FIELD_COUNT];
    let status = unsafe {
        prodex_runtime_quota_summary_sort_key_v1(
            RUNTIME_QUOTA_SUMMARY_SORT_KEY_ABI_VERSION,
            input.route_band,
            input.weekly_status,
            input.five_hour_status,
            input.weekly_remaining,
            input.five_hour_remaining,
            input.weekly_reset_at,
            input.five_hour_reset_at,
            output.as_mut_ptr(),
        )
    };
    if status == -4 {
        return Err(crate::MojoError::AbiMismatch);
    }
    if status == -1 {
        return Err(crate::MojoError::InvalidInput);
    }
    if status != 0 {
        return Err(crate::MojoError::InvalidOutput);
    }
    if output[0] != input.route_band
        || !(0..=4).contains(&output[1])
        || !(0..=4).contains(&output[2])
        || !(0..=4).contains(&output[3])
        || !(0..=100).contains(&output[4])
        || output[5] != input.weekly_remaining
        || output[6] != input.five_hour_remaining
        || output[7] != input.weekly_reset_at
        || output[8] != input.five_hour_reset_at
    {
        return Err(crate::MojoError::InvalidOutput);
    }
    Ok(QuotaSummarySortKey {
        route_band: output[0],
        route_band_rank: output[1],
        weekly_status_rank: output[2],
        five_hour_status_rank: output[3],
        reserve_floor: output[4],
        weekly_remaining: output[5],
        five_hour_remaining: output[6],
        weekly_reset_at: output[7],
        five_hour_reset_at: output[8],
    })
}

pub fn pressure_band_for_route(
    five_hour: Option<(i64, i64)>,
    weekly: Option<(i64, i64)>,
    route_kind: i64,
) -> Result<i64, MojoError> {
    if five_hour.is_some_and(|(_, present)| !matches!(present, 0 | 1))
        || weekly.is_some_and(|(_, present)| !matches!(present, 0 | 1))
        || !(0..=3).contains(&route_kind)
    {
        return Err(MojoError::InvalidInput);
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
) -> Result<Vec<QuotaScore>, MojoError> {
    if inputs.len() > RUNTIME_QUOTA_SCORE_MAX_COUNT || !(0..=3).contains(&route_kind) {
        return Err(MojoError::InvalidInput);
    }
    let main_route = matches!(route_kind, 0 | 2);
    inputs
        .iter()
        .map(|input| {
            if !valid_window(input.five_hour_remaining, input.five_hour_pressure)
                || !valid_window(input.weekly_remaining, input.weekly_pressure)
            {
                return Err(MojoError::InvalidInput);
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
) -> Result<Vec<QuotaScore>, MojoError> {
    if inputs.len() > RUNTIME_QUOTA_SCORE_MAX_COUNT || !(0..=3).contains(&route_kind) {
        return Err(MojoError::InvalidInput);
    }
    let main_route = matches!(route_kind, 0 | 2);
    inputs
        .iter()
        .map(|input| {
            if input.scale_bps < 0
                || !valid_window(input.five_hour_remaining, input.five_hour_pressure)
                || !valid_window(input.weekly_remaining, input.weekly_pressure)
            {
                return Err(MojoError::InvalidInput);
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

#[cfg(test)]
mod summary_sort_tests {
    use super::*;

    #[test]
    fn summary_sort_key_preserves_rank_and_remaining_tie_breaks() {
        let key = quota_summary_sort_key(QuotaSummarySortKeyInput {
            route_band: 2,
            weekly_status: 3,
            five_hour_status: 1,
            weekly_remaining: 24,
            five_hour_remaining: 9,
            weekly_reset_at: 400,
            five_hour_reset_at: 300,
        })
        .expect("compiled Mojo summary sort key should be valid");
        assert_eq!(
            key,
            QuotaSummarySortKey {
                route_band: 2,
                route_band_rank: 2,
                weekly_status_rank: 3,
                five_hour_status_rank: 1,
                reserve_floor: 9,
                weekly_remaining: 24,
                five_hour_remaining: 9,
                weekly_reset_at: 400,
                five_hour_reset_at: 300,
            }
        );
    }

    #[test]
    fn summary_sort_key_rejects_invalid_tags_and_percentages() {
        assert_eq!(
            quota_summary_sort_key(QuotaSummarySortKeyInput {
                route_band: 5,
                weekly_status: 0,
                five_hour_status: 0,
                weekly_remaining: 0,
                five_hour_remaining: 0,
                weekly_reset_at: 0,
                five_hour_reset_at: 0,
            }),
            Err(crate::MojoError::InvalidInput)
        );
        assert_eq!(
            quota_summary_sort_key(QuotaSummarySortKeyInput {
                route_band: 0,
                weekly_status: 0,
                five_hour_status: 0,
                weekly_remaining: 101,
                five_hour_remaining: 0,
                weekly_reset_at: 0,
                five_hour_reset_at: 0,
            }),
            Err(crate::MojoError::InvalidInput)
        );
    }

    #[test]
    fn summary_sort_key_abi_rejects_version_and_pointer_errors() {
        assert_eq!(
            unsafe {
                prodex_runtime_quota_summary_sort_key_v1(
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    std::ptr::null_mut(),
                )
            },
            -4
        );
        assert_eq!(
            unsafe {
                prodex_runtime_quota_summary_sort_key_v1(
                    1,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    std::ptr::null_mut(),
                )
            },
            -1
        );
        let mut output = [0_i64; RUNTIME_QUOTA_SUMMARY_SORT_KEY_FIELD_COUNT];
        assert_eq!(
            unsafe {
                prodex_runtime_quota_summary_sort_key_v1(
                    1,
                    0,
                    0,
                    0,
                    101,
                    0,
                    0,
                    0,
                    output.as_mut_ptr(),
                )
            },
            -1
        );
    }
}
