use prodex_quota::{RuntimeQuotaWindowStatus, RuntimeQuotaWindowSummary};
use std::fmt;

/// Observations used to select an eligible profile for automatic credit redemption.
#[derive(Debug, Clone, Copy)]
pub struct RuntimeAutoRedeemCandidate<'a> {
    pub plan_type: Option<&'a str>,
    pub available_count: i64,
    pub weekly: RuntimeQuotaWindowSummary,
    pub inflight_count: i64,
    pub health_sort_key: i64,
    pub order_index: i64,
}

pub const RUNTIME_AUTO_REDEEM_PLAN_MAX_COUNT: usize = 256;
const MAX_PLAN_TYPE_BYTES: usize = 4_096;
const NATURAL_RESET_GRACE_SECONDS: i64 = 5 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidRuntimeAutoRedeemPlanInput;

impl fmt::Display for InvalidRuntimeAutoRedeemPlanInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid auto-redeem planner input")
    }
}

impl std::error::Error for InvalidRuntimeAutoRedeemPlanInput {}

/// A credit is worthwhile only when the exhausted weekly window will stay blocked.
pub fn runtime_auto_redeem_candidate_is_eligible(
    weekly: RuntimeQuotaWindowSummary,
    available_count: i64,
    now: i64,
) -> bool {
    available_count > 0
        && weekly.status == RuntimeQuotaWindowStatus::Exhausted
        && weekly.reset_at != i64::MAX
        && weekly.reset_at.saturating_sub(now) > NATURAL_RESET_GRACE_SECONDS
}

/// Return the first best eligible candidate's index after validating the whole pool.
pub fn runtime_auto_redeem_plan<'a>(
    inputs: impl IntoIterator<Item = RuntimeAutoRedeemCandidate<'a>>,
    now: i64,
) -> Result<Option<usize>, InvalidRuntimeAutoRedeemPlanInput> {
    let mut selected = None;
    for (index, input) in inputs.into_iter().enumerate() {
        if index >= RUNTIME_AUTO_REDEEM_PLAN_MAX_COUNT
            || input
                .plan_type
                .is_some_and(|plan| plan.len() > MAX_PLAN_TYPE_BYTES)
            || input.inflight_count < 0
            || input.health_sort_key < 0
            || input.order_index < 0
        {
            return Err(InvalidRuntimeAutoRedeemPlanInput);
        }
        if !runtime_auto_redeem_candidate_is_eligible(input.weekly, input.available_count, now) {
            continue;
        }
        let key = (
            plan_priority(input.plan_type),
            input.weekly.reset_at.saturating_neg(),
            input.inflight_count,
            input.health_sort_key,
            input.order_index,
        );
        if selected.is_none_or(|(_, best_key)| key < best_key) {
            selected = Some((index, key));
        }
    }
    Ok(selected.map(|(index, _)| index))
}

fn plan_priority(plan_type: Option<&str>) -> u8 {
    // Longer normalized names cannot match any of the recognized aliases.
    let mut normalized = [0; b"enterprise".len()];
    let mut len = 0;
    for byte in plan_type.unwrap_or_default().trim().bytes() {
        if matches!(byte, b' ' | b'-' | b'_') {
            continue;
        }
        let Some(next) = normalized.get_mut(len) else {
            return 2;
        };
        *next = byte.to_ascii_lowercase();
        len += 1;
    }
    match &normalized[..len] {
        b"plus" => 0,
        b"free" | b"basic" => 1,
        b"prolite" | b"pro" | b"pro5x" | b"5x" | b"pro20x" | b"pro20" | b"20x" | b"ultra"
        | b"max" | b"team" | b"business" | b"enterprise" => 3,
        _ => 2,
    }
}

#[cfg(test)]
#[path = "../tests/src/auto_redeem.rs"]
mod tests;
