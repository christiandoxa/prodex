use super::{KernelError, SmartContextCapsuleInput, SmartContextCapsulePlan};

const SMART_CONTEXT_CAPSULE_MAX_COUNT: usize = 65_536;
const SMART_CONTEXT_POLICY_REASON_ALL: u64 = (1 << 10) - 1;
const SMART_CONTEXT_POLICY_REASON_EXACTNESS: u64 = 1 << 0;
const SMART_CONTEXT_POLICY_REASON_STATIC_CHANGED: u64 = 1 << 1;
const SMART_CONTEXT_POLICY_REASON_MISSING_REFS: u64 = 1 << 2;
const SMART_CONTEXT_POLICY_REASON_UNKNOWN_WINDOW: u64 = 1 << 3;
const SMART_CONTEXT_POLICY_REASON_UNSAFE_ACCOUNTING: u64 = 1 << 4;
const SMART_CONTEXT_POLICY_REASON_PLENTY: u64 = 1 << 6;

/// Classify the available-context budget using the existing thresholds.
pub fn smart_context_budget_tier(available_tokens: u64) -> Result<i64, KernelError> {
    Ok(if available_tokens >= 16_000 {
        0
    } else if available_tokens >= 8_000 {
        1
    } else if available_tokens >= 2_000 {
        2
    } else {
        3
    })
}

/// Plan the memory-capsule token budget from the already-decoded policy.
pub fn smart_context_memory_capsule_token_budget(
    available_context_tokens: Option<u64>,
    mode: i64,
    tier: i64,
    max_rehydrate_tokens: u64,
    reason_bits: u64,
    accounting_safe: bool,
) -> Result<u64, KernelError> {
    if !(0..=3).contains(&mode)
        || !(0..=3).contains(&tier)
        || reason_bits & !SMART_CONTEXT_POLICY_REASON_ALL != 0
    {
        return Err(KernelError::InvalidInput);
    }

    if accounting_safe
        && mode == 0
        && tier == 0
        && reason_bits == SMART_CONTEXT_POLICY_REASON_PLENTY
    {
        return Ok(u64::MAX);
    }
    if !accounting_safe
        || reason_bits
            & (SMART_CONTEXT_POLICY_REASON_EXACTNESS
                | SMART_CONTEXT_POLICY_REASON_STATIC_CHANGED
                | SMART_CONTEXT_POLICY_REASON_MISSING_REFS
                | SMART_CONTEXT_POLICY_REASON_UNKNOWN_WINDOW
                | SMART_CONTEXT_POLICY_REASON_UNSAFE_ACCOUNTING)
            != 0
        || available_context_tokens.is_none()
    {
        return Ok(0);
    }

    let mode_budget = match mode {
        3 => 256,
        2 => 1_024,
        1 => 4_096,
        0 => match tier {
            0 | 1 => 4_096,
            2 => 1_024,
            3 => 256,
            _ => return Err(KernelError::InvalidInput),
        },
        _ => return Err(KernelError::InvalidInput),
    };
    Ok(mode_budget
        .min(max_rehydrate_tokens)
        .min(available_context_tokens.unwrap_or_default()))
}

/// Admit an ordered capsule list with a bounded greedy token budget.
pub fn plan_smart_context_capsules(
    inputs: &[SmartContextCapsuleInput],
    token_budget: usize,
) -> Result<SmartContextCapsulePlan, KernelError> {
    if inputs.len() > SMART_CONTEXT_CAPSULE_MAX_COUNT {
        return Err(KernelError::InvalidInput);
    }
    let mut used_tokens = 0;
    let mut selected = Vec::with_capacity(inputs.len());
    for input in inputs {
        let fits = input.token_cost <= token_budget - used_tokens;
        selected.push(fits);
        if fits {
            used_tokens += input.token_cost;
        }
    }
    Ok(SmartContextCapsulePlan {
        selected,
        used_tokens,
    })
}
