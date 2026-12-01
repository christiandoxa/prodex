use super::*;
use std::cmp::Ordering;

pub(in crate::smart_context) fn smart_context_u64_budget_tier(
    available_tokens: u64,
) -> SmartContextTokenBudgetTier {
    match prodex_mojo_core::rich::smart_context_budget_tier(available_tokens)
        .expect("Mojo Smart Context budget tier returned invalid output")
    {
        0 => SmartContextTokenBudgetTier::Exact,
        1 => SmartContextTokenBudgetTier::Large,
        2 => SmartContextTokenBudgetTier::Condensed,
        3 => SmartContextTokenBudgetTier::Minimal,
        _ => unreachable!("Mojo Smart Context budget tier was validated"),
    }
}

pub(in crate::smart_context) fn smart_context_u64_saturating_usize(value: u64) -> usize {
    if value > usize::MAX as u64 {
        usize::MAX
    } else {
        value as usize
    }
}

pub(in crate::smart_context) fn smart_context_memory_capsule_token_budget_impl(
    accounting: &SmartContextObservedTokenAccounting,
    policy: &SmartContextAdaptiveBudgetPolicy,
) -> usize {
    let mode = match policy.mode {
        SmartContextBudgetMode::ExactPassThrough => {
            prodex_mojo_core::runtime::SMART_CONTEXT_BUDGET_MODE_EXACT
        }
        SmartContextBudgetMode::LargeLossless => {
            prodex_mojo_core::runtime::SMART_CONTEXT_BUDGET_MODE_LARGE
        }
        SmartContextBudgetMode::ArtifactCondensed => {
            prodex_mojo_core::runtime::SMART_CONTEXT_BUDGET_MODE_CONDENSED
        }
        SmartContextBudgetMode::MinimalRefsOnly => {
            prodex_mojo_core::runtime::SMART_CONTEXT_BUDGET_MODE_MINIMAL
        }
    };
    let tier = match policy.tier {
        SmartContextTokenBudgetTier::Exact => 0,
        SmartContextTokenBudgetTier::Large => 1,
        SmartContextTokenBudgetTier::Condensed => 2,
        SmartContextTokenBudgetTier::Minimal => 3,
    };
    let reason_bits = policy.reasons.iter().fold(0_u64, |bits, reason| {
        bits | match reason {
            SmartContextBudgetPolicyReason::ExactnessRequired => 1 << 0,
            SmartContextBudgetPolicyReason::StaticContextChanged => 1 << 1,
            SmartContextBudgetPolicyReason::MissingRehydrateRefs => 1 << 2,
            SmartContextBudgetPolicyReason::UnknownTokenWindow => 1 << 3,
            SmartContextBudgetPolicyReason::UnsafeAccounting => 1 << 4,
            SmartContextBudgetPolicyReason::RecentRewriteSavingsSafe => 1 << 5,
            SmartContextBudgetPolicyReason::PlentyOfBudget => 1 << 6,
            SmartContextBudgetPolicyReason::ModerateBudget => 1 << 7,
            SmartContextBudgetPolicyReason::TightBudget => 1 << 8,
            SmartContextBudgetPolicyReason::CriticalBudget => 1 << 9,
        }
    });
    smart_context_u64_saturating_usize(
        prodex_mojo_core::rich::smart_context_memory_capsule_token_budget(
            accounting.available_context_tokens,
            mode,
            tier,
            policy.max_rehydrate_tokens,
            reason_bits,
            accounting.accounting_risks.is_empty(),
        )
        .expect("Mojo Smart Context capsule budget returned invalid output"),
    )
}

pub(in crate::smart_context) fn smart_context_select_memory_capsules_impl(
    capsules: impl IntoIterator<Item = SmartContextMemoryCapsule>,
    token_budget: usize,
) -> SmartContextMemoryCapsuleSelection {
    let mut capsules = capsules.into_iter().collect::<Vec<_>>();
    let order = capsule_order(&capsules);

    let mut selected_ids = Vec::new();
    let mut omitted_ids = Vec::new();
    let mut used_tokens = 0;
    for batch in order.chunks(65_536) {
        let inputs = batch
            .iter()
            .map(|&index| {
                let capsule = &capsules[index];
                prodex_mojo_core::rich::SmartContextCapsuleInput {
                    token_cost: capsule.token_cost,
                    required: capsule.required,
                }
            })
            .collect::<Vec<_>>();
        let plan = prodex_mojo_core::rich::plan_smart_context_capsules(
            &inputs,
            token_budget - used_tokens,
        )
        .expect("Mojo Smart Context capsule selector returned invalid output");
        used_tokens += plan.used_tokens;
        for (&index, selected) in batch.iter().zip(plan.selected) {
            let id = std::mem::take(&mut capsules[index].id);
            if selected {
                selected_ids.push(id);
            } else {
                omitted_ids.push(id);
            }
        }
    }
    SmartContextMemoryCapsuleSelection {
        selected_ids,
        omitted_ids,
        used_tokens,
    }
}

fn capsule_order(capsules: &[SmartContextMemoryCapsule]) -> Vec<usize> {
    const MAX_CAPSULES: usize = 65_537;
    assert!(
        capsules.len() <= MAX_CAPSULES,
        "Smart Context capsule ordering accepts up to {MAX_CAPSULES} entries"
    );
    let mut order = (0..capsules.len()).collect::<Vec<_>>();
    let mut scratch = vec![0; capsules.len()];
    let mut width = 1;

    // NaN comparisons fall back to cost and ID. Keep the original merge order
    // because this comparison can be non-transitive.
    while width < order.len() {
        for (source, target) in order.chunks(2 * width).zip(scratch.chunks_mut(2 * width)) {
            let (mut left, mut right) = source.split_at(width.min(source.len()));
            let mut written = 0;
            while let (Some((&first, left_rest)), Some((&second, right_rest))) =
                (left.split_first(), right.split_first())
            {
                if capsule_before(&capsules[second], &capsules[first]) {
                    target[written] = second;
                    right = right_rest;
                } else {
                    target[written] = first;
                    left = left_rest;
                }
                written += 1;
            }
            let (left_target, right_target) = target[written..].split_at_mut(left.len());
            left_target.copy_from_slice(left);
            right_target.copy_from_slice(right);
        }
        std::mem::swap(&mut order, &mut scratch);
        width *= 2;
    }
    order
}

fn capsule_before(left: &SmartContextMemoryCapsule, right: &SmartContextMemoryCapsule) -> bool {
    match (left.required, right.required) {
        (true, false) => true,
        (false, true) => false,
        (true, true) => left.id < right.id,
        (false, false) => right
            .relevance
            .partial_cmp(&left.relevance)
            .unwrap_or(Ordering::Equal)
            .then_with(|| left.token_cost.cmp(&right.token_cost))
            .then_with(|| left.id.cmp(&right.id))
            .is_lt(),
    }
}

#[cfg(test)]
#[path = "../../../tests/src/smart_context/token_budget.rs"]
mod tests;
