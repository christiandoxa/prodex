#[path = "smart_context_normalization/budget.rs"]
mod budget;
#[path = "smart_context_normalization/fingerprint_wire.rs"]
mod fingerprint_wire;
#[path = "smart_context_normalization/static_context.rs"]
mod static_context;
#[path = "smart_context_normalization/volatile.rs"]
mod volatile;

use crate::KernelError;

fn smart_context_whitespace(ch: char) -> bool {
    matches!(
        ch,
        '\t'..='\r'
            | ' '
            | '\u{0085}'
            | '\u{00a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'..='\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
    )
}

pub use budget::{
    plan_smart_context_capsules, smart_context_budget_tier,
    smart_context_memory_capsule_token_budget,
};
pub use fingerprint_wire::{
    smart_context_scope_digest_text, smart_context_scope_parse, smart_context_scope_preimage,
    smart_context_static_digest_text, smart_context_static_overflow_accumulate,
    smart_context_static_overflow_preimage, smart_context_static_truncation_line,
};
pub use static_context::{
    SmartContextStaticPayloadItem, canonicalize_smart_context_static_text,
    smart_context_static_bounded_id, smart_context_static_bounded_text,
    smart_context_static_context_noise_line, smart_context_static_prompt_payload,
};
pub use volatile::normalize_smart_context_volatile;

/// Which volatile-value policy the normalizer should apply.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartContextNormalizationMode {
    CommandOutput = 0,
    StaticContext = 1,
}

/// The already-ordered inputs for memory-capsule admission.
#[derive(Debug, Clone, Copy)]
pub struct SmartContextCapsuleInput {
    pub token_cost: usize,
    pub required: bool,
}

/// The admission result for an ordered memory-capsule list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartContextCapsulePlan {
    pub selected: Vec<bool>,
    pub used_tokens: usize,
}

#[cfg(test)]
#[path = "smart_context_normalization/static_canonicalization_tests.rs"]
mod static_canonicalization_tests;
