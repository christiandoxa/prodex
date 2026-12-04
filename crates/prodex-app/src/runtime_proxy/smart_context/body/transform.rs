//! Smart-context JSON body transform steps that need proxy-state access.

use super::super::{
    RuntimeSmartContextBudget, RuntimeSmartContextProxyState, RuntimeSmartContextTransformOutcome,
};
use super::{
    runtime_smart_context_append_inline_reference_protocol,
    runtime_smart_context_dedupe_input_text_within_request,
    runtime_smart_context_rehydrate_value_with_budget,
};
use std::io;

pub(super) struct RuntimeSmartContextBodyTransformInput<'a> {
    pub(super) budget: &'a RuntimeSmartContextBudget,
    pub(super) body_exceeds_critical_signal_limit: bool,
}

pub(super) fn runtime_smart_context_transform_body(
    input: RuntimeSmartContextBodyTransformInput<'_>,
    state: &mut RuntimeSmartContextProxyState,
    value: &mut serde_json::Value,
) -> RuntimeSmartContextTransformOutcome {
    let mut outcome = RuntimeSmartContextTransformOutcome::default();
    let budget_allows_rewrite =
        input.budget.policy.mode != runtime_proxy_crate::SmartContextBudgetMode::ExactPassThrough;
    runtime_smart_context_rehydrate_value_with_budget(
        value,
        &state.artifacts,
        input.budget.available_tokens,
        input.budget.tier,
        &mut outcome.stats,
    );
    let rehydration_exceeds_critical_signal_limit = outcome.stats.rehydrated_refs > 0
        && (input.body_exceeds_critical_signal_limit
            || !runtime_smart_context_value_within_critical_signal_limit(value));
    if budget_allows_rewrite && !rehydration_exceeds_critical_signal_limit {
        runtime_smart_context_dedupe_input_text_within_request(value, &mut outcome.stats);
        runtime_smart_context_append_inline_reference_protocol(value, &outcome.stats);
    }
    outcome
}

fn runtime_smart_context_value_within_critical_signal_limit(value: &serde_json::Value) -> bool {
    let mut counter = RuntimeSmartContextJsonByteCounter { bytes: 0 };
    serde_json::to_writer(&mut counter, value).is_ok()
}

struct RuntimeSmartContextJsonByteCounter {
    bytes: usize,
}

impl io::Write for RuntimeSmartContextJsonByteCounter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let Some(bytes) = self.bytes.checked_add(buffer.len()) else {
            return Err(io::Error::other("serialized JSON byte count overflowed"));
        };
        if bytes > prodex_context::MAX_CRITICAL_SIGNAL_INPUT_BYTES {
            return Err(io::Error::other(
                "serialized JSON exceeds the critical-signal input limit",
            ));
        }
        self.bytes = bytes;
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
