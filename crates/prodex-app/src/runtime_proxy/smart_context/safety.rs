use super::RuntimeSmartContextBudget;

pub(super) fn runtime_smart_context_affinity_pressure_rewrite_allowed(
    exactness: &runtime_proxy_crate::SmartContextExactnessGuard,
    budget: &RuntimeSmartContextBudget,
) -> bool {
    runtime_proxy_crate::smart_context_affinity_pressure_rewrite_allowed(
        runtime_proxy_crate::SmartContextAffinityPressureRewriteInput {
            exactness_guard: exactness,
            tier: budget.tier,
            available_tokens: budget.available_tokens,
            policy_reasons: &budget.policy.reasons,
        },
    )
}
