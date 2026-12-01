use crate::{AdditionalRateLimit, UsageResponse, WindowPair, find_main_window};
use prodex_mojo_core::{
    MojoError,
    quota::{
        QUOTA_CAPACITY_LANE_MAIN, QUOTA_CAPACITY_LANE_UNKNOWN_ADDITIONAL, QuotaAdmissionValue,
        QuotaCapacityInput, QuotaCapacityOutput, quota_capacity_for_input,
    },
};
use prodex_runtime_state::RuntimeRouteKind;

/// Checks explicit backend admission state plus the bucket's own windows.
pub fn additional_rate_limit_is_usable(additional: &AdditionalRateLimit) -> bool {
    classify_additional_rate_limit_is_usable(additional)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct QuotaCapacityCandidate<'a> {
    pub pair: &'a WindowPair,
    pub output: QuotaCapacityOutput,
}

pub(crate) fn quota_capacity_candidates_for_usage_at(
    usage: &UsageResponse,
    route_kind: RuntimeRouteKind,
    now: i64,
) -> Result<Vec<QuotaCapacityCandidate<'_>>, MojoError> {
    let scale_bps = crate::usage_plan_capacity_pressure_scale_bps(usage);
    let classify = |pair, lane, allowed, limit_reached| {
        let input =
            quota_capacity_input_for_pair(pair, lane, allowed, limit_reached, scale_bps, now);
        let output = quota_capacity_for_input(&input, route_kind as i64)?;
        Ok(QuotaCapacityCandidate { pair, output })
    };
    usage
        .rate_limit
        .iter()
        .map(|pair| classify(pair, QUOTA_CAPACITY_LANE_MAIN, None, None))
        .chain(usage.additional_rate_limits.iter().map(|additional| {
            classify(
                &additional.rate_limit,
                QUOTA_CAPACITY_LANE_UNKNOWN_ADDITIONAL,
                additional.allowed,
                additional.limit_reached,
            )
        }))
        .collect()
}

pub(crate) fn classify_additional_rate_limit_is_usable(additional: &AdditionalRateLimit) -> bool {
    let input = quota_capacity_input_for_pair(
        &additional.rate_limit,
        QUOTA_CAPACITY_LANE_UNKNOWN_ADDITIONAL,
        additional.allowed,
        additional.limit_reached,
        10_000,
        0,
    );
    quota_capacity_for_input(&input, RuntimeRouteKind::Standard as i64)
        .expect("quota capacity classification failed")
        .usable
}

pub(crate) fn quota_capacity_for_window_pair(
    pair: &WindowPair,
) -> Result<QuotaCapacityOutput, MojoError> {
    let input =
        quota_capacity_input_for_pair(pair, QUOTA_CAPACITY_LANE_MAIN, None, None, 10_000, 0);
    quota_capacity_for_input(&input, RuntimeRouteKind::Standard as i64)
}

fn quota_capacity_input_for_pair(
    pair: &WindowPair,
    lane: i64,
    allowed: Option<bool>,
    limit_reached: Option<bool>,
    scale_bps: i64,
    now: i64,
) -> QuotaCapacityInput {
    let (five_hour_used_percent, five_hour_has_value, five_hour_reset_at) =
        quota_capacity_window_input(pair, "5h");
    let (weekly_used_percent, weekly_has_value, weekly_reset_at) =
        quota_capacity_window_input(pair, "weekly");
    let primary_used_percent = pair
        .primary_window
        .as_ref()
        .and_then(|window| window.used_percent);
    let secondary_used_percent = pair
        .secondary_window
        .as_ref()
        .and_then(|window| window.used_percent);
    QuotaCapacityInput {
        lane,
        pair_allowed: pair.allowed,
        outer_allowed: allowed,
        pair_limit_reached: pair.limit_reached,
        outer_limit_reached: limit_reached,
        rate_limit_reached_type: admission_value(&pair.extra, "rate_limit_reached_type"),
        camel_rate_limit_reached_type: admission_value(&pair.extra, "rateLimitReachedType"),
        spend_control_reached: admission_value(&pair.extra, "spend_control_reached"),
        camel_spend_control_reached: admission_value(&pair.extra, "spendControlReached"),
        ordinary_usage_allowed: admission_value(&pair.extra, "ordinaryUsageAllowed"),
        five_hour_used_percent,
        five_hour_has_value,
        five_hour_reset_at,
        weekly_used_percent,
        weekly_has_value,
        weekly_reset_at,
        primary_used_percent: primary_used_percent.unwrap_or_default(),
        primary_has_value: primary_used_percent.is_some(),
        secondary_used_percent: secondary_used_percent.unwrap_or_default(),
        secondary_has_value: secondary_used_percent.is_some(),
        scale_bps,
        now,
    }
}

fn quota_capacity_window_input(pair: &WindowPair, label: &str) -> (i64, bool, i64) {
    let window = find_main_window(pair, label);
    let used_percent = window.and_then(|window| window.used_percent);
    let reset_at = window.and_then(|window| window.reset_at);
    (
        used_percent.unwrap_or_default(),
        used_percent.is_some(),
        reset_at.unwrap_or(i64::MAX),
    )
}

fn admission_value(
    extra: &std::collections::BTreeMap<String, serde_json::Value>,
    key: &str,
) -> QuotaAdmissionValue {
    crate::quota_admission_value(extra.get(key))
}
