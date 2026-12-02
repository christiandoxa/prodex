#[path = "runtime_decisions/rewrite_safety.rs"]
mod rewrite_safety;
pub use rewrite_safety::{
    SmartContextJsonShapeViolation, SmartContextRewriteQualityInput,
    SmartContextRewriteSamplePolicyInput, smart_context_json_shape_scan,
    smart_context_rewrite_sample_policy, smart_context_rewrite_telemetry_quality_risk,
};

mod calibration;
mod smart_context_policy;
mod tuning;
pub use calibration::{
    SmartContextCalibrationBucket, SmartContextCalibrationSample, SmartContextCalibrationUsage,
    smart_context_calibration_models_match, smart_context_calibration_observed_input,
};
pub use smart_context_policy::*;
pub use tuning::{
    RuntimeClockSourceClass, RuntimeConfigScalarInput, RuntimeConfigScalarStatus,
    RuntimeWebSearchModeClass, runtime_clock_source_class, runtime_config_scalar_bool,
    runtime_config_scalar_compat_bool_default_true, runtime_config_scalar_compat_flag,
    runtime_config_scalar_compat_u64, runtime_config_scalar_positive_i64,
    runtime_config_scalar_positive_u64, runtime_config_scalar_unsigned,
    runtime_web_search_mode_class,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextTokenUsageInput {
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextTokenUsageSummary {
    pub observed_input_tokens: u64,
    pub observed_cached_input_tokens: u64,
    pub observed_output_tokens: u64,
    pub observed_reasoning_tokens: u64,
    pub last_input_tokens: u64,
    pub last_accounted_input_tokens: u64,
    pub last_observed_context_tokens: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextTokenAccountingInput {
    pub model_context_window_tokens: Option<u64>,
    pub reserved_output_tokens: u64,
    pub current_input_tokens: u64,
    pub estimated_current_request_tokens: u64,
    pub observed_input_tokens: u64,
    pub observed_cached_input_tokens: u64,
    pub observed_output_tokens: u64,
    pub observed_reasoning_tokens: u64,
    pub last_accounted_input_tokens: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextTokenAccountingSummary {
    pub observed_uncached_input_tokens: u64,
    pub observed_total_tokens: u64,
    pub observed_context_tokens: u64,
    pub current_request_accounted_tokens: u64,
    pub effective_input_tokens: u64,
    pub effective_input_source: i64,
    pub available_context_tokens: Option<u64>,
    pub risk_bits: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextCalibratedEstimateInput {
    pub body_bytes: u64,
    pub baseline_estimate: u64,
    pub observed_accounted_input: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextAdaptiveBudgetPlan {
    pub tier: i64,
    pub mode: i64,
    pub max_inline_bytes: u64,
    pub max_rehydrate_tokens: u64,
    pub reason_bits: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextAdaptiveBudgetPlanInput {
    pub available_context_tokens: Option<u64>,
    pub exactness_required: bool,
    pub static_context_changed: bool,
    pub missing_rehydrate_refs: bool,
    pub unknown_token_window: bool,
    pub unsafe_accounting: bool,
    pub safe_rewrites: usize,
    pub fallback_rewrites: usize,
    pub saved_tokens: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextBudgetAdjustment {
    pub max_inline_bytes: u64,
    pub max_inline_tool_output_bytes: u64,
    pub max_rehydrate_tokens: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextRewriteTelemetryInput {
    pub body_bytes_before: u64,
    pub body_bytes_after: u64,
    pub tokens_before: u64,
    pub tokens_after: u64,
    pub token_count_source: i64,
    pub safe: bool,
    pub fallback: bool,
    pub quality_risk: bool,
}

pub const SMART_CONTEXT_BUDGET_MODE_EXACT: i64 = 0;
pub const SMART_CONTEXT_BUDGET_MODE_LARGE: i64 = 1;
pub const SMART_CONTEXT_BUDGET_MODE_CONDENSED: i64 = 2;
pub const SMART_CONTEXT_BUDGET_MODE_MINIMAL: i64 = 3;
pub const SMART_CONTEXT_BUDGET_DECISION_NO_CHANGE: i64 = 0;
pub const SMART_CONTEXT_BUDGET_DECISION_RELAX: i64 = 1;
pub const SMART_CONTEXT_BUDGET_DECISION_TIGHTEN: i64 = 2;
pub const SMART_CONTEXT_POLICY_REASON_EXACTNESS_REQUIRED: u64 = 1 << 0;
pub const SMART_CONTEXT_POLICY_REASON_STATIC_CONTEXT_CHANGED: u64 = 1 << 1;
pub const SMART_CONTEXT_POLICY_REASON_MISSING_REHYDRATE_REFS: u64 = 1 << 2;
pub const SMART_CONTEXT_POLICY_REASON_UNKNOWN_TOKEN_WINDOW: u64 = 1 << 3;
pub const SMART_CONTEXT_POLICY_REASON_UNSAFE_ACCOUNTING: u64 = 1 << 4;
pub const SMART_CONTEXT_POLICY_REASON_RECENT_REWRITE_SAVINGS_SAFE: u64 = 1 << 5;
pub const SMART_CONTEXT_POLICY_REASON_PLENTY_OF_BUDGET: u64 = 1 << 6;
pub const SMART_CONTEXT_POLICY_REASON_MODERATE_BUDGET: u64 = 1 << 7;
pub const SMART_CONTEXT_POLICY_REASON_TIGHT_BUDGET: u64 = 1 << 8;
pub const SMART_CONTEXT_POLICY_REASON_CRITICAL_BUDGET: u64 = 1 << 9;
pub const SMART_CONTEXT_POLICY_REASON_ALL: u64 = (1 << 10) - 1;

pub const SMART_CONTEXT_TOKEN_ACCOUNTING_MAX_COUNT: usize = 256;
pub const SMART_CONTEXT_ACCOUNTING_SOURCE_CURRENT_TOKENS: i64 = 0;
pub const SMART_CONTEXT_ACCOUNTING_SOURCE_BODY_ESTIMATE: i64 = 1;
pub const SMART_CONTEXT_ACCOUNTING_SOURCE_OBSERVED_HISTORY: i64 = 2;
pub const SMART_CONTEXT_ACCOUNTING_SOURCE_UNKNOWN: i64 = 3;
pub const SMART_CONTEXT_ACCOUNTING_RISK_UNKNOWN_WINDOW: u64 = 1 << 0;
pub const SMART_CONTEXT_ACCOUNTING_RISK_ZERO_WINDOW: u64 = 1 << 1;
pub const SMART_CONTEXT_ACCOUNTING_RISK_RESERVED_OUTPUT: u64 = 1 << 2;
pub const SMART_CONTEXT_ACCOUNTING_RISK_UNKNOWN_INPUT: u64 = 1 << 3;
pub const SMART_CONTEXT_ACCOUNTING_RISK_ALL: u64 = (1 << 4) - 1;

pub fn smart_context_token_usage_summary_batch(
    inputs: &[SmartContextTokenUsageInput],
) -> Result<SmartContextTokenUsageSummary, crate::KernelError> {
    if inputs.len() > SMART_CONTEXT_TOKEN_ACCOUNTING_MAX_COUNT {
        return Err(crate::KernelError::InvalidInput);
    }
    let mut summary = SmartContextTokenUsageSummary {
        observed_input_tokens: 0,
        observed_cached_input_tokens: 0,
        observed_output_tokens: 0,
        observed_reasoning_tokens: 0,
        last_input_tokens: 0,
        last_accounted_input_tokens: 0,
        last_observed_context_tokens: 0,
    };
    for input in inputs {
        summary.observed_input_tokens = summary
            .observed_input_tokens
            .saturating_add(input.input_tokens);
        summary.observed_cached_input_tokens = summary
            .observed_cached_input_tokens
            .saturating_add(input.cached_input_tokens);
        summary.observed_output_tokens = summary
            .observed_output_tokens
            .saturating_add(input.output_tokens);
        summary.observed_reasoning_tokens = summary
            .observed_reasoning_tokens
            .saturating_add(input.reasoning_tokens);
    }
    if let Some(last) = inputs.last() {
        summary.last_input_tokens = last.input_tokens;
        let context = last
            .input_tokens
            .saturating_add(last.output_tokens)
            .saturating_add(last.reasoning_tokens);
        summary.last_accounted_input_tokens = if last.input_tokens == 0 {
            last.cached_input_tokens
        } else {
            last.input_tokens
        };
        summary.last_observed_context_tokens = if context == 0 {
            last.cached_input_tokens
        } else {
            context
        };
    }
    Ok(summary)
}

pub fn smart_context_token_usage_summary_self_test() -> bool {
    smart_context_token_usage_summary_batch(&[
        SmartContextTokenUsageInput {
            input_tokens: 20,
            cached_input_tokens: 4,
            output_tokens: 3,
            reasoning_tokens: 1,
        },
        SmartContextTokenUsageInput {
            input_tokens: 0,
            cached_input_tokens: 8,
            output_tokens: 0,
            reasoning_tokens: 0,
        },
    ])
    .is_ok_and(|summary| {
        summary.observed_input_tokens == 20
            && summary.observed_cached_input_tokens == 12
            && summary.observed_output_tokens == 3
            && summary.observed_reasoning_tokens == 1
            && summary.last_input_tokens == 0
            && summary.last_accounted_input_tokens == 8
            && summary.last_observed_context_tokens == 8
    })
}

pub fn smart_context_token_accounting(
    input: SmartContextTokenAccountingInput,
) -> Result<SmartContextTokenAccountingSummary, crate::KernelError> {
    let observed_total_tokens = input
        .observed_input_tokens
        .saturating_add(input.observed_output_tokens);
    let current_request_accounted_tokens = input
        .current_input_tokens
        .max(input.estimated_current_request_tokens);
    let effective_input_tokens =
        current_request_accounted_tokens.max(input.last_accounted_input_tokens);
    let effective_input_source = if effective_input_tokens == 0 {
        SMART_CONTEXT_ACCOUNTING_SOURCE_UNKNOWN
    } else if input.last_accounted_input_tokens > current_request_accounted_tokens {
        SMART_CONTEXT_ACCOUNTING_SOURCE_OBSERVED_HISTORY
    } else if current_request_accounted_tokens == input.current_input_tokens {
        SMART_CONTEXT_ACCOUNTING_SOURCE_CURRENT_TOKENS
    } else {
        SMART_CONTEXT_ACCOUNTING_SOURCE_BODY_ESTIMATE
    };
    let mut risk_bits = match input.model_context_window_tokens {
        None => SMART_CONTEXT_ACCOUNTING_RISK_UNKNOWN_WINDOW,
        Some(0) => SMART_CONTEXT_ACCOUNTING_RISK_ZERO_WINDOW,
        Some(window) if input.reserved_output_tokens >= window => {
            SMART_CONTEXT_ACCOUNTING_RISK_RESERVED_OUTPUT
        }
        Some(_) => 0,
    };
    if effective_input_source == SMART_CONTEXT_ACCOUNTING_SOURCE_UNKNOWN {
        risk_bits |= SMART_CONTEXT_ACCOUNTING_RISK_UNKNOWN_INPUT;
    }
    Ok(SmartContextTokenAccountingSummary {
        observed_uncached_input_tokens: input
            .observed_input_tokens
            .saturating_sub(input.observed_cached_input_tokens),
        observed_total_tokens,
        observed_context_tokens: observed_total_tokens
            .saturating_add(input.observed_reasoning_tokens),
        current_request_accounted_tokens,
        effective_input_tokens,
        effective_input_source,
        available_context_tokens: input.model_context_window_tokens.map(|window| {
            window
                .saturating_sub(effective_input_tokens)
                .saturating_sub(input.reserved_output_tokens)
        }),
        risk_bits,
    })
}

pub fn smart_context_exactness_plan(
    exact_mode: bool,
    previous_response_present: bool,
    turn_state_present: bool,
    session_present: bool,
    tool_output_without_artifact: bool,
) -> Result<(i64, u64), crate::KernelError> {
    let reasons = [
        exact_mode,
        previous_response_present,
        turn_state_present,
        session_present,
        tool_output_without_artifact,
    ]
    .into_iter()
    .enumerate()
    .fold(0, |bits, (index, set)| bits | (u64::from(set) << index));
    Ok((i64::from(reasons != 0), reasons))
}

pub const SMART_CONTEXT_CALIBRATION_MAX_COUNT: usize = 64;

pub fn smart_context_calibrated_estimate_batch(
    inputs: &[SmartContextCalibratedEstimateInput],
) -> Result<Vec<u64>, crate::KernelError> {
    if inputs.len() > SMART_CONTEXT_CALIBRATION_MAX_COUNT {
        return Err(crate::KernelError::InvalidInput);
    }
    Ok(inputs
        .iter()
        .map(|input| {
            let baseline = input.baseline_estimate;
            let Some(observed) = input.observed_accounted_input else {
                return baseline;
            };
            let byte_floor = input.body_bytes.div_ceil(4).div_ceil(2).max(1) + 64;
            let observed = observed.saturating_mul(9).saturating_add(7) / 8 + 64;
            let estimate = byte_floor.max(observed);
            if estimate > baseline.saturating_mul(2) {
                baseline
            } else {
                estimate
            }
        })
        .collect())
}

fn scale_ceil(value: u64) -> u64 {
    if value == u64::MAX {
        value
    } else {
        value.saturating_mul(5).saturating_add(3) / 4
    }
}

fn recent_decision(safe: usize, fallback: usize, saved: u64) -> i64 {
    if fallback > 0 || saved < (safe as u64).saturating_mul(256) {
        SMART_CONTEXT_BUDGET_DECISION_TIGHTEN
    } else if safe > 0 {
        SMART_CONTEXT_BUDGET_DECISION_RELAX
    } else {
        SMART_CONTEXT_BUDGET_DECISION_NO_CHANGE
    }
}

pub fn smart_context_adaptive_budget_plan(
    input: SmartContextAdaptiveBudgetPlanInput,
) -> Result<SmartContextAdaptiveBudgetPlan, crate::KernelError> {
    use super::rich::smart_context_budget_tier;
    let available = input.available_context_tokens.unwrap_or(u64::MAX);
    let tier = smart_context_budget_tier(available)?;
    let flags = [
        input.exactness_required,
        input.static_context_changed,
        input.missing_rehydrate_refs,
        input.available_context_tokens.is_none() || input.unknown_token_window,
        input.unsafe_accounting,
    ];
    let mut reasons = flags
        .into_iter()
        .enumerate()
        .fold(0, |bits, (index, set)| bits | (u64::from(set) << index));
    let exact = SMART_CONTEXT_POLICY_REASON_EXACTNESS_REQUIRED
        | SMART_CONTEXT_POLICY_REASON_STATIC_CONTEXT_CHANGED
        | SMART_CONTEXT_POLICY_REASON_UNKNOWN_TOKEN_WINDOW
        | SMART_CONTEXT_POLICY_REASON_UNSAFE_ACCOUNTING;
    if reasons & exact != 0 {
        return Ok(SmartContextAdaptiveBudgetPlan {
            tier,
            mode: SMART_CONTEXT_BUDGET_MODE_EXACT,
            max_inline_bytes: u64::MAX,
            max_rehydrate_tokens: available,
            reason_bits: reasons,
        });
    }
    let (mut mode, mut inline, mut rehydrate, tier_reason) = match tier {
        0 => (
            SMART_CONTEXT_BUDGET_MODE_EXACT,
            u64::MAX,
            available,
            SMART_CONTEXT_POLICY_REASON_PLENTY_OF_BUDGET,
        ),
        1 => (
            SMART_CONTEXT_BUDGET_MODE_LARGE,
            32_768,
            12_000,
            SMART_CONTEXT_POLICY_REASON_MODERATE_BUDGET,
        ),
        2 => (
            SMART_CONTEXT_BUDGET_MODE_CONDENSED,
            8_192,
            4_000,
            SMART_CONTEXT_POLICY_REASON_TIGHT_BUDGET,
        ),
        3 => (
            SMART_CONTEXT_BUDGET_MODE_MINIMAL,
            1_024,
            1_000,
            SMART_CONTEXT_POLICY_REASON_CRITICAL_BUDGET,
        ),
        _ => return Err(crate::KernelError::InvalidOutput),
    };
    reasons |= tier_reason;
    let decision = recent_decision(
        input.safe_rewrites,
        input.fallback_rewrites,
        input.saved_tokens,
    );
    if tier == 1 && decision == SMART_CONTEXT_BUDGET_DECISION_RELAX {
        reasons |= SMART_CONTEXT_POLICY_REASON_RECENT_REWRITE_SAVINGS_SAFE;
        if !input.missing_rehydrate_refs {
            inline = 65_536;
        }
    }
    if input.missing_rehydrate_refs {
        mode = SMART_CONTEXT_BUDGET_MODE_CONDENSED;
        inline = inline.min(8_192);
        rehydrate = rehydrate.min(4_000);
    }
    if decision == SMART_CONTEXT_BUDGET_DECISION_RELAX {
        inline = if tier == 1 {
            inline.saturating_mul(2).min(65_536)
        } else {
            scale_ceil(inline)
        };
        rehydrate = scale_ceil(rehydrate);
    } else if decision == SMART_CONTEXT_BUDGET_DECISION_TIGHTEN {
        if inline > 256 && inline != u64::MAX {
            inline = (inline.saturating_mul(9) / 10).max(256);
        }
        if rehydrate > 1 && rehydrate != u64::MAX {
            rehydrate = (rehydrate.saturating_mul(9) / 10).max(1);
        }
    }
    Ok(SmartContextAdaptiveBudgetPlan {
        tier,
        mode,
        max_inline_bytes: inline,
        max_rehydrate_tokens: rehydrate.min(available),
        reason_bits: reasons,
    })
}

pub fn smart_context_budget_adjustment(
    tier: i64,
    mode: i64,
    max_inline_bytes: u64,
    mut max_inline_tool_output_bytes: u64,
    mut max_rehydrate_tokens: u64,
    decision: i64,
    available_context_tokens: Option<u64>,
) -> Result<SmartContextBudgetAdjustment, crate::KernelError> {
    if !(0..=3).contains(&tier) || !(0..=3).contains(&mode) || !(0..=2).contains(&decision) {
        return Err(crate::KernelError::InvalidInput);
    }
    let mut inline = max_inline_bytes;
    if mode != SMART_CONTEXT_BUDGET_MODE_EXACT {
        if decision == SMART_CONTEXT_BUDGET_DECISION_RELAX {
            if tier == 1 {
                if max_inline_tool_output_bytes < 65_536 {
                    max_inline_tool_output_bytes =
                        max_inline_tool_output_bytes.saturating_mul(2).min(65_536);
                }
            } else {
                max_inline_tool_output_bytes =
                    scale_ceil(max_inline_tool_output_bytes).max(max_inline_tool_output_bytes);
            }
            max_rehydrate_tokens = scale_ceil(max_rehydrate_tokens).max(max_rehydrate_tokens);
        } else if decision == SMART_CONTEXT_BUDGET_DECISION_TIGHTEN {
            if max_inline_tool_output_bytes > 256 {
                max_inline_tool_output_bytes =
                    (max_inline_tool_output_bytes.saturating_mul(9) / 10).max(256);
            }
            if max_rehydrate_tokens > 1 {
                max_rehydrate_tokens = (max_rehydrate_tokens.saturating_mul(9) / 10).max(1);
            }
        }
        if decision != SMART_CONTEXT_BUDGET_DECISION_NO_CHANGE {
            inline = max_inline_tool_output_bytes;
        }
        max_rehydrate_tokens =
            max_rehydrate_tokens.min(available_context_tokens.unwrap_or(u64::MAX));
    }
    Ok(SmartContextBudgetAdjustment {
        max_inline_bytes: inline,
        max_inline_tool_output_bytes,
        max_rehydrate_tokens,
    })
}

pub const SMART_CONTEXT_REWRITE_TELEMETRY_MAX_COUNT: usize = 64;

pub fn smart_context_rewrite_telemetry_budget_decision(
    inputs: &[SmartContextRewriteTelemetryInput],
    recent_safe_rewrites: usize,
    recent_fallback_rewrites: usize,
    recent_saved_tokens: u64,
) -> Result<i64, crate::KernelError> {
    if inputs.len() > SMART_CONTEXT_REWRITE_TELEMETRY_MAX_COUNT {
        return Err(crate::KernelError::InvalidInput);
    }
    let samples = &inputs[..inputs.len().min(4)];
    let mut unsafe_sample = false;
    let mut saved = 0_u64;
    let mut ratio_total = 0_u64;
    for sample in samples {
        if !matches!(sample.token_count_source, 0 | 1) {
            return Err(crate::KernelError::InvalidInput);
        }
        unsafe_sample |= !sample.safe
            || sample.fallback
            || sample.quality_risk
            || sample.token_count_source != 1
            || sample.tokens_after >= sample.tokens_before
            || sample.body_bytes_after >= sample.body_bytes_before;
        saved = saved.saturating_add(sample.tokens_before.saturating_sub(sample.tokens_after));
        ratio_total = ratio_total.saturating_add(
            sample
                .body_bytes_after
                .saturating_mul(100)
                .checked_div(sample.body_bytes_before)
                .unwrap_or(100),
        );
    }
    if unsafe_sample {
        return Ok(SMART_CONTEXT_BUDGET_DECISION_TIGHTEN);
    }
    if samples.len() < 2 {
        return Ok(recent_decision(
            recent_safe_rewrites,
            recent_fallback_rewrites,
            recent_saved_tokens,
        ));
    }
    let min_saved = samples.len() as u64 * 256;
    let average_ratio = ratio_total / samples.len() as u64;
    Ok(if saved >= min_saved && average_ratio <= 70 {
        SMART_CONTEXT_BUDGET_DECISION_RELAX
    } else if saved < min_saved || average_ratio >= 85 {
        SMART_CONTEXT_BUDGET_DECISION_TIGHTEN
    } else {
        SMART_CONTEXT_BUDGET_DECISION_NO_CHANGE
    })
}

#[cfg(test)]
#[path = "runtime_decisions/rewrite_quality_risk_tests.rs"]
mod rewrite_quality_risk_tests;

#[cfg(test)]
#[path = "runtime_decisions/json_shape_scan_tests.rs"]
mod json_shape_scan_tests;
