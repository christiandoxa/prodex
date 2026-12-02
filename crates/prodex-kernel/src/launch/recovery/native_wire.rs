use super::{
    InPlaceRecoveryAction, NativeGoalStatus, NativeThreadStatus, in_place_recovery_action,
};

/// Observed native fields after the host verifies home, thread and workspace identity.
/// Numeric options retain Serde's signed-integer type check, including overflow rejection.
#[derive(Clone, Copy, Debug)]
pub struct NativeRecoveryWireInput<'a> {
    pub thread_status: Option<&'a str>,
    pub expected_goal: bool,
    pub goal_present: bool,
    pub goal_status: Option<&'a str>,
    pub token_budget_present: bool,
    pub token_budget_is_null: bool,
    pub token_budget: Option<i64>,
    pub tokens_used: Option<i64>,
}

/// Classify native statuses and budgets, then use the existing in-place recovery policy.
pub fn in_place_recovery_action_from_wire(
    input: NativeRecoveryWireInput<'_>,
) -> InPlaceRecoveryAction {
    let thread = match input.thread_status {
        Some("idle") => NativeThreadStatus::Idle,
        Some("systemError") => NativeThreadStatus::SystemError,
        Some("active") => NativeThreadStatus::Active,
        Some("notLoaded") => NativeThreadStatus::NotLoaded,
        _ => NativeThreadStatus::Unknown,
    };
    let goal = match (input.goal_present, input.goal_status) {
        (false, _) => NativeGoalStatus::Absent,
        (true, Some("active")) => NativeGoalStatus::Active,
        (true, Some("blocked")) => NativeGoalStatus::Blocked,
        (true, Some("usageLimited")) => NativeGoalStatus::UsageLimited,
        (true, Some("paused")) => NativeGoalStatus::Paused,
        (true, Some("budgetLimited")) => NativeGoalStatus::BudgetLimited,
        (true, Some("complete")) => NativeGoalStatus::Complete,
        (true, _) => NativeGoalStatus::Unknown,
    };
    let budget_available = !input.token_budget_present
        || input.token_budget_is_null
        || matches!((input.token_budget, input.tokens_used),
            (Some(limit), Some(used)) if limit > 0 && used >= 0 && used < limit);
    in_place_recovery_action(true, thread, input.expected_goal, goal, budget_available)
}

#[cfg(test)]
#[path = "native_wire_tests.rs"]
mod tests;
