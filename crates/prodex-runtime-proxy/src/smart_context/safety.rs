use super::*;

pub const SMART_CONTEXT_MAX_JSON_DEPTH: usize = 64;
pub const SMART_CONTEXT_MAX_JSON_NODES: usize = 50_000;

pub fn smart_context_unsupported_json_shape_reason(
    value: &serde_json::Value,
) -> Option<&'static str> {
    // Serde_json remains the host-owned tree representation. Mojo owns
    // safety limits and first-violation precedence, evaluated in the
    // original depth-first/LIFO order across bounded batches.
    let mut stack = vec![(value, 1usize)];
    let mut previous_nodes = 0usize;
    while !stack.is_empty() {
        let mut depths = Vec::with_capacity(1_024);
        for _ in 0..1_024 {
            let Some((value, depth)) = stack.pop() else {
                break;
            };
            depths.push(u64::try_from(depth).expect("JSON structural depth fits u64"));
            match value {
                serde_json::Value::Array(items) => {
                    stack.extend(items.iter().map(|item| (item, depth.saturating_add(1))));
                }
                serde_json::Value::Object(object) => {
                    stack.extend(object.values().map(|item| (item, depth.saturating_add(1))));
                }
                _ => {}
            }
        }
        if let Some(reason) =
            prodex_mojo_core::runtime::smart_context_json_shape_scan(&depths, previous_nodes)
                .expect("Mojo Smart Context JSON shape policy returned invalid output")
        {
            return Some(match reason {
                prodex_mojo_core::runtime::SmartContextJsonShapeViolation::DepthLimit => {
                    "json_depth_limit"
                }
                prodex_mojo_core::runtime::SmartContextJsonShapeViolation::NodeLimit => {
                    "json_node_limit"
                }
            });
        }
        previous_nodes += depths.len();
    }
    None
}

#[derive(Debug, Clone, Copy)]
pub struct SmartContextAffinityPressureRewriteInput<'a> {
    pub exactness_guard: &'a SmartContextExactnessGuard,
    pub tier: SmartContextTokenBudgetTier,
    pub available_tokens: usize,
    pub policy_reasons: &'a [SmartContextBudgetPolicyReason],
}

pub fn smart_context_affinity_pressure_rewrite_allowed(
    input: SmartContextAffinityPressureRewriteInput<'_>,
) -> bool {
    use SmartContextBudgetPolicyReason as BudgetReason;
    use SmartContextExactnessReason as ExactnessReason;

    input.exactness_guard.decision == SmartContextExactnessDecision::RequireExact
        && !input.exactness_guard.reasons.is_empty()
        && input
            .exactness_guard
            .reasons
            .iter()
            .all(|reason| match reason {
                ExactnessReason::PreviousResponseAffinity
                | ExactnessReason::TurnStateAffinity
                | ExactnessReason::SessionAffinity => true,
                ExactnessReason::ExplicitExactMode | ExactnessReason::ToolOutputWithoutArtifact => {
                    false
                }
            })
        && input.policy_reasons.iter().all(|reason| match reason {
            BudgetReason::StaticContextChanged
            | BudgetReason::UnknownTokenWindow
            | BudgetReason::UnsafeAccounting => false,
            BudgetReason::ExactnessRequired
            | BudgetReason::MissingRehydrateRefs
            | BudgetReason::RecentRewriteSavingsSafe
            | BudgetReason::PlentyOfBudget
            | BudgetReason::ModerateBudget
            | BudgetReason::TightBudget
            | BudgetReason::CriticalBudget => true,
        })
}

pub fn smart_context_affinity_pressure_rewrite_guard(
    exactness: &SmartContextExactnessGuard,
) -> SmartContextExactnessGuard {
    SmartContextExactnessGuard {
        decision: SmartContextExactnessDecision::Allow,
        reasons: exactness.reasons.clone(),
    }
}
