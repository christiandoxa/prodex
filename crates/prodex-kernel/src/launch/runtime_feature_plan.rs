//! Deterministic Codex runtime feature planning.
use crate::KernelError;
use std::cmp::Reverse;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum RuntimeFeatureWebSearchMode {
    Disabled = 0,
    Cached = 1,
    Indexed = 2,
    Live = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeFeatureClockSource {
    System,
    External,
}

/// Normalized, non-secret inputs for Codex runtime feature planning.
pub struct RuntimeFeatureConfigInput<'a> {
    pub web_search_mode: Option<RuntimeFeatureWebSearchMode>,
    pub rollout_budget_limit: Option<u64>,
    pub rollout_budget_reminders: &'a [u64],
    pub rollout_budget_sampling_weight: Option<f64>,
    pub rollout_budget_prefill_weight: Option<f64>,
    pub current_time_reminder: bool,
    pub current_time_reminder_interval: Option<u64>,
    pub current_time_clock_source: Option<RuntimeFeatureClockSource>,
    pub respect_system_proxy: bool,
    pub no_respect_system_proxy: bool,
}

/// Validated choices for rendering the original numeric settings as Codex overrides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeFeatureConfigPlan {
    pub web_search_mode: Option<RuntimeFeatureWebSearchMode>,
    pub rollout_budget_enabled: bool,
    /// Descending, unique thresholds. Empty when rollout-budget settings are disabled.
    pub rollout_budget_reminders: Vec<u64>,
    pub rollout_budget_sampling_weight: bool,
    pub rollout_budget_prefill_weight: bool,
    pub current_time_reminder_enabled: bool,
    pub current_time_reminder_interval: bool,
    pub current_time_clock_source: Option<RuntimeFeatureClockSource>,
    pub respect_system_proxy: Option<bool>,
}

/// Plan Codex runtime-feature overrides.
pub fn plan_runtime_feature_config(
    input: RuntimeFeatureConfigInput<'_>,
) -> Result<RuntimeFeatureConfigPlan, KernelError> {
    let rollout_limit = input.rollout_budget_limit.filter(|limit| *limit > 1);
    let rollout_budget_enabled = rollout_limit.is_some();
    let rollout_budget_reminders = rollout_limit.map_or_else(Vec::new, |limit| {
        normalized_rollout_reminders(input.rollout_budget_reminders, limit)
    });
    let weight_enabled = |weight: Option<f64>| {
        rollout_budget_enabled && weight.is_some_and(|weight| weight.is_finite() && weight >= 0.0)
    };
    let current_time_reminder_enabled = input.current_time_reminder
        || input.current_time_reminder_interval.is_some()
        || input.current_time_clock_source.is_some();
    let respect_system_proxy = if input.respect_system_proxy {
        Some(true)
    } else {
        input.no_respect_system_proxy.then_some(false)
    };
    Ok(RuntimeFeatureConfigPlan {
        web_search_mode: input.web_search_mode,
        rollout_budget_enabled,
        rollout_budget_reminders,
        rollout_budget_sampling_weight: weight_enabled(input.rollout_budget_sampling_weight),
        rollout_budget_prefill_weight: weight_enabled(input.rollout_budget_prefill_weight),
        current_time_reminder_enabled,
        current_time_reminder_interval: input
            .current_time_reminder_interval
            .is_some_and(|interval| interval > 0),
        current_time_clock_source: input.current_time_clock_source,
        respect_system_proxy,
    })
}

fn normalized_rollout_reminders(configured: &[u64], limit: u64) -> Vec<u64> {
    let is_valid = |reminder: &u64| *reminder > 0 && *reminder < limit;
    let mut reminders = configured
        .iter()
        .copied()
        .filter(is_valid)
        .collect::<Vec<_>>();
    if reminders.is_empty() {
        // Saturate before dividing to preserve thresholds for extreme limits.
        reminders.extend(
            [75, 50, 25]
                .map(|percent| limit.saturating_mul(percent) / 100)
                .into_iter()
                .filter(is_valid),
        );
    }
    reminders.sort_unstable_by_key(|&reminder| Reverse(reminder));
    reminders.dedup();
    reminders
}
