use super::{ProfileScheduleInput, ProfileScoreInput, RUNTIME_PROFILE_SCHEDULE_MAX_COUNT};
use crate::KernelError;
use std::cmp::Reverse;

pub fn profile_schedule_batch(inputs: &[ProfileScheduleInput]) -> Result<Vec<usize>, KernelError> {
    if inputs.len() > RUNTIME_PROFILE_SCHEDULE_MAX_COUNT
        || inputs.iter().any(|input| {
            let score = input.score;
            score.weekly_pressure < 0
                || score.five_hour_pressure < 0
                || score.scale_bps < 0
                || score.weekly_remaining < 0
                || score.weekly_remaining > 100
                || score.five_hour_remaining < 0
                || score.five_hour_remaining > 100
                || score.weekly_weight < 0
                || input.provider_priority < 0
                || !(0..=1).contains(&input.quota_source)
                || input.order_index < 0
        })
    {
        return Err(KernelError::InvalidInput);
    }

    let scores: Vec<_> = inputs
        .iter()
        .map(|input| pressure_score(input.score))
        .collect();
    let Some((best_priority, best_total)) = inputs
        .iter()
        .zip(&scores)
        .map(|(input, score)| (input.provider_priority, score.total))
        .min()
    else {
        return Ok(Vec::new());
    };

    let near_optimal_threshold = pressure_with_margin(best_total, 1_000);
    let mut order: Vec<_> = (0..inputs.len()).collect();
    order.sort_unstable_by_key(|&index| {
        let input = &inputs[index];
        let score = &scores[index];
        // Cooldown and recent selection only separate near-optimal profiles.
        let near_optimal =
            input.provider_priority == best_priority && score.total <= near_optimal_threshold;
        let last_selected_at = if near_optimal {
            input.last_selected_at
        } else {
            i64::MIN
        };
        let weekly_remaining = input.score.weekly_remaining;
        let five_hour_remaining = input.score.five_hour_remaining;
        (
            input.provider_priority,
            !near_optimal,
            near_optimal && input.in_selection_cooldown,
            last_selected_at,
            score.total,
            score.weekly,
            score.five_hour,
            (
                Reverse(weekly_remaining.min(five_hour_remaining)),
                Reverse(weekly_remaining),
                Reverse(five_hour_remaining),
            ),
            (
                input.weekly_reset_at,
                input.five_hour_reset_at,
                input.quota_source,
            ),
            !input.preferred,
            input.order_index,
            index,
        )
    });

    if let Some(position) = order
        .iter()
        .position(|&index| inputs[index].affinity_preferred && !inputs[index].in_selection_cooldown)
        && position > 0
    {
        let preferred = order[position];
        let selected = order[0];
        if inputs[preferred].provider_priority == inputs[selected].provider_priority
            && scores[preferred].total <= pressure_with_margin(scores[selected].total, 500)
        {
            order[..=position].rotate_right(1);
        }
    }

    Ok(order)
}

struct PressureScore {
    total: i64,
    weekly: i64,
    five_hour: i64,
}

fn pressure_score(input: ProfileScoreInput) -> PressureScore {
    let scale = |pressure: i64| {
        if pressure == i64::MAX {
            i64::MAX
        } else {
            pressure.saturating_mul(input.scale_bps) / 10_000
        }
    };
    let weekly = scale(input.weekly_pressure);
    let five_hour = scale(input.five_hour_pressure);
    let reserve_bias =
        if !input.windows_complete || input.weekly_remaining == 0 || input.five_hour_remaining == 0
        {
            i64::MAX / 4
        } else if input.weekly_remaining <= 10 || input.five_hour_remaining <= 5 {
            1_000_000
        } else if input.weekly_remaining <= 20 || input.five_hour_remaining <= 10 {
            250_000
        } else {
            0
        };
    PressureScore {
        total: reserve_bias
            .saturating_add(weekly.saturating_mul(input.weekly_weight))
            .saturating_add(five_hour),
        weekly,
        five_hour,
    }
}

fn pressure_with_margin(total: i64, margin_bps: i64) -> i64 {
    let margin = (total / 10_000) * margin_bps + ((total % 10_000) * margin_bps) / 10_000;
    total.saturating_add(margin)
}
