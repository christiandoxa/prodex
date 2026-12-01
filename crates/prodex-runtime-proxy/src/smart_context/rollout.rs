use crate::smart_context::smart_context_sha256_digest;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SmartContextRolloutMode {
    #[default]
    Apply,
    Shadow,
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartContextRolloutDecisionInput {
    pub enabled: bool,
    pub explicit_exact_mode: bool,
    pub shadow_mode: bool,
    pub canary_percent: u8,
    pub stable_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartContextRolloutDecision {
    pub mode: SmartContextRolloutMode,
    pub canary_bucket: u16,
    pub canary_percent: u8,
    pub reason: &'static str,
}

impl SmartContextRolloutDecision {
    #[cfg(test)]
    pub(crate) fn applies_rewrite(&self) -> bool {
        self.mode == SmartContextRolloutMode::Apply
    }

    pub fn computes_shadow(&self) -> bool {
        self.mode == SmartContextRolloutMode::Shadow
    }
}

pub fn smart_context_rollout_decision(
    input: SmartContextRolloutDecisionInput,
) -> SmartContextRolloutDecision {
    use SmartContextRolloutMode::{Apply, Disabled, Shadow};

    let canary_bucket = smart_context_rollout_bucket(&input.stable_key);
    let canary_percent = input.canary_percent.min(100);
    let (mode, reason) = if !input.enabled {
        (Disabled, "disabled")
    } else if input.explicit_exact_mode {
        (Disabled, "explicit_exact")
    } else if input.shadow_mode {
        (Shadow, "shadow")
    } else if canary_percent == 100 {
        (Apply, "enabled")
    } else if canary_bucket >= u16::from(canary_percent) * 100 {
        (Disabled, "canary_out")
    } else {
        (Apply, "canary_in")
    };
    SmartContextRolloutDecision {
        mode,
        canary_bucket,
        canary_percent,
        reason,
    }
}

pub fn smart_context_rollout_bucket(stable_key: &str) -> u16 {
    let [
        first,
        second,
        third,
        fourth,
        fifth,
        sixth,
        seventh,
        eighth,
        ..,
    ] = smart_context_sha256_digest(stable_key.as_bytes());
    (u64::from_be_bytes([first, second, third, fourth, fifth, sixth, seventh, eighth]) % 10_000)
        as u16
}
