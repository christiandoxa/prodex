use crate::KernelError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrecommitBudgetPlan {
    pub attempt_limit: usize,
    pub budget_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaSnapshotPlanInput {
    pub five_hour_status: i64,
    pub five_hour_remaining: i64,
    pub five_hour_reset_at: i64,
    pub weekly_status: i64,
    pub weekly_remaining: i64,
    pub weekly_reset_at: i64,
    pub route_kind: i64,
    pub checked_at: i64,
    pub now: i64,
    pub stale_grace_seconds: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaSnapshotPlan {
    pub five_hour_status: i64,
    pub five_hour_remaining: i64,
    pub five_hour_reset_at: i64,
    pub weekly_status: i64,
    pub weekly_remaining: i64,
    pub weekly_reset_at: i64,
    pub route_band: i64,
    pub hold_active: bool,
    pub hold_expired: bool,
    pub usable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaGatePlanInput {
    pub five_hour_status: i64,
    pub five_hour_reset_at: i64,
    pub weekly_status: i64,
    pub weekly_reset_at: i64,
    pub route_kind: i64,
    pub source: i64,
    pub has_continuation_context: bool,
    pub has_alternative_quota_profile: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaGatePlan {
    pub requires_precommit_live_probe: bool,
    pub requires_live_source_after_probe: bool,
    pub block_reason: i64,
    pub blocking_reset_at: Option<i64>,
    pub initial_decision: i64,
    pub initial_reason: i64,
    pub final_blocked: bool,
    pub final_reason: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum CompactRetryStage {
    Start = 0,
    AfterAutoRedeem = 1,
    AfterBackoff = 2,
    AfterQuotaFallback = 3,
    AfterAffinityRecovery = 4,
    AfterAffinityRelease = 5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompactRetryDecisionInput<'a> {
    pub stage: CompactRetryStage,
    pub overload: bool,
    pub auto_redeemed: bool,
    pub owner_retry_used: bool,
    pub quota_fallback_available: Option<bool>,
    pub committed: bool,
    pub candidate_profile: &'a str,
    pub current_profile: &'a str,
    pub compact_followup_profile: Option<&'a str>,
    pub previous_response_profile: Option<&'a str>,
    pub session_profile: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactRetryAction {
    TryAutoRedeem,
    RetryOwnerOverload,
    MarkRetryBackoff,
    CheckQuotaFallback,
    ReturnQuotaExhausted,
    RecoverHardAffinity,
    ReleaseQuotaState,
    ReturnAffinityFailure,
    RotateQuota,
    RotateOverload,
    ReturnCommitted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactRetryReason {
    Quota,
    Overload,
}

impl CompactRetryReason {
    pub fn label(self) -> &'static str {
        match self {
            Self::Quota => "quota",
            Self::Overload => "overload",
        }
    }

    pub fn recovery_label(self) -> &'static str {
        match self {
            Self::Quota => "compact_quota",
            Self::Overload => "compact_overload",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompactRetryDecision {
    pub action: CompactRetryAction,
    pub reason: CompactRetryReason,
}

pub fn compact_retry_decision(
    input: CompactRetryDecisionInput<'_>,
) -> Result<CompactRetryDecision, KernelError> {
    use CompactRetryAction::*;
    use CompactRetryStage::*;

    let valid_stage = match input.stage {
        AfterQuotaFallback => !input.overload && input.quota_fallback_available.is_some(),
        _ => input.quota_fallback_available.is_none(),
    };
    if !valid_stage {
        return Err(KernelError::InvalidInput);
    }

    let candidate = Some(input.candidate_profile);
    let previous_response_match = input.previous_response_profile == candidate;
    let hard_affinity = input.compact_followup_profile == candidate
        || previous_response_match
        || input.session_profile == candidate;
    let owner_match = hard_affinity || input.current_profile == input.candidate_profile;
    let action = if input.committed {
        ReturnCommitted
    } else {
        match input.stage {
            Start if !input.overload && !input.auto_redeemed => TryAutoRedeem,
            Start | AfterAutoRedeem if input.overload && owner_match && !input.owner_retry_used => {
                RetryOwnerOverload
            }
            Start | AfterAutoRedeem => MarkRetryBackoff,
            AfterBackoff if input.overload && hard_affinity => RecoverHardAffinity,
            AfterBackoff if input.overload => RotateOverload,
            AfterBackoff => CheckQuotaFallback,
            AfterQuotaFallback if input.quota_fallback_available == Some(false) => {
                ReturnQuotaExhausted
            }
            AfterQuotaFallback if hard_affinity => RecoverHardAffinity,
            AfterQuotaFallback => ReleaseQuotaState,
            AfterAffinityRecovery
                if hard_affinity && (input.overload || previous_response_match) =>
            {
                ReturnAffinityFailure
            }
            AfterAffinityRecovery if input.overload => RotateOverload,
            AfterAffinityRecovery => ReleaseQuotaState,
            AfterAffinityRelease if hard_affinity => ReturnAffinityFailure,
            AfterAffinityRelease => RotateQuota,
        }
    };
    let reason = if input.overload {
        CompactRetryReason::Overload
    } else {
        CompactRetryReason::Quota
    };
    Ok(CompactRetryDecision { action, reason })
}

/// Canonical retry exhaustion; elapsed time alone cannot reject unsent work.
pub fn precommit_budget_exhausted(
    attempts: usize,
    elapsed_ms: u64,
    attempt_limit: usize,
    budget_ms: u64,
) -> Result<bool, KernelError> {
    if attempt_limit == 0 {
        return Err(KernelError::InvalidOutput);
    }
    Ok(attempts >= attempt_limit || (attempts > 0 && elapsed_ms >= budget_ms))
}

#[allow(clippy::too_many_arguments)]
pub fn precommit_budget_plan(
    continuation: bool,
    pressure_mode: bool,
    standard_attempt_limit: usize,
    standard_budget_ms: u64,
    continuation_attempt_limit: usize,
    continuation_budget_ms: u64,
    pressure_attempt_limit: usize,
    pressure_budget_ms: u64,
    profile_count: usize,
    attempts_per_profile: usize,
) -> Result<PrecommitBudgetPlan, KernelError> {
    if standard_attempt_limit == 0
        || continuation_attempt_limit == 0
        || pressure_attempt_limit == 0
        || attempts_per_profile == 0
    {
        return Err(KernelError::InvalidOutput);
    }
    let (base_attempt_limit, base_budget_ms) = if continuation {
        (continuation_attempt_limit, continuation_budget_ms)
    } else if pressure_mode {
        (pressure_attempt_limit, pressure_budget_ms)
    } else {
        (standard_attempt_limit, standard_budget_ms)
    };
    let attempt_limit =
        base_attempt_limit.max(profile_count.max(1).saturating_mul(attempts_per_profile));
    let scaled_budget =
        (u128::from(base_budget_ms) * attempt_limit as u128).div_ceil(base_attempt_limit as u128);
    Ok(PrecommitBudgetPlan {
        attempt_limit,
        budget_ms: u64::try_from(scaled_budget).unwrap_or(u64::MAX),
    })
}

/// Snapshot values are already classified observations, not percentage-policy
/// inputs. Preserve signed remaining values exactly until an expired or unknown
/// window becomes neutral, matching the existing Rust snapshot contract.
pub fn quota_snapshot_plan(
    input: QuotaSnapshotPlanInput,
) -> Result<QuotaSnapshotPlan, KernelError> {
    if !(0..=4).contains(&input.five_hour_status)
        || !(0..=4).contains(&input.weekly_status)
        || !(0..=3).contains(&input.route_kind)
        || input.stale_grace_seconds < 0
    {
        return Err(KernelError::InvalidInput);
    }
    let normalize = |status, remaining, reset_at| {
        if reset_at != i64::MAX && reset_at <= input.now {
            (0, 100, reset_at)
        } else {
            (status, remaining, reset_at)
        }
    };
    let mut five_hour = normalize(
        input.five_hour_status,
        input.five_hour_remaining,
        input.five_hour_reset_at,
    );
    let mut weekly = normalize(
        input.weekly_status,
        input.weekly_remaining,
        input.weekly_reset_at,
    );
    let neutral = (0, 100, i64::MAX);
    if five_hour.0 == 4 && weekly.0 != 4 {
        five_hour = neutral;
    } else if weekly.0 == 4 && five_hour.0 != 4 {
        weekly = neutral;
    }

    let mut hold_active = false;
    let mut hold_expired = false;
    for (status, reset) in [
        (input.five_hour_status, input.five_hour_reset_at),
        (input.weekly_status, input.weekly_reset_at),
    ] {
        if status == 3 && reset != i64::MAX {
            hold_active |= reset > input.now;
            hold_expired |= reset <= input.now;
        }
    }

    Ok(QuotaSnapshotPlan {
        five_hour_status: five_hour.0,
        five_hour_remaining: five_hour.1,
        five_hour_reset_at: five_hour.2,
        weekly_status: weekly.0,
        weekly_remaining: weekly.1,
        weekly_reset_at: weekly.2,
        route_band: five_hour.0.max(weekly.0),
        hold_active,
        hold_expired,
        usable: hold_active
            || (!hold_expired
                && input.now.saturating_sub(input.checked_at) <= input.stale_grace_seconds),
    })
}

pub fn quota_gate_plan(input: QuotaGatePlanInput) -> Result<QuotaGatePlan, KernelError> {
    if !(0..=4).contains(&input.five_hour_status)
        || !(0..=4).contains(&input.weekly_status)
        || !(0..=3).contains(&input.route_kind)
        || !(-1..=1).contains(&input.source)
    {
        return Err(KernelError::InvalidInput);
    }
    let main_route = matches!(input.route_kind, 0 | 2);
    let needs_live_probe = main_route && input.source != 0;
    let statuses = [input.five_hour_status, input.weekly_status];
    let requires_precommit_live_probe =
        needs_live_probe && statuses.into_iter().any(|status| matches!(status, 2 | 4));
    let requires_live_source_after_probe = needs_live_probe && statuses.contains(&4);
    let block_reason = i64::from(input.five_hour_status == 3);
    let blocking_reset_at = [
        (input.five_hour_status, input.five_hour_reset_at),
        (input.weekly_status, input.weekly_reset_at),
    ]
    .into_iter()
    .filter_map(|(status, reset)| {
        (status == 3 && !matches!(reset, i64::MIN | i64::MAX)).then_some(reset)
    })
    .max();

    let (initial_decision, initial_reason) =
        if input.has_continuation_context && input.source == 1 && block_reason != 0 {
            (2, block_reason)
        } else {
            (i64::from(requires_precommit_live_probe), 0)
        };
    let final_reason =
        if main_route && input.has_alternative_quota_profile && input.weekly_status == 3 {
            1
        } else if requires_live_source_after_probe && input.has_alternative_quota_profile {
            3
        } else {
            block_reason
        };

    Ok(QuotaGatePlan {
        requires_precommit_live_probe,
        requires_live_source_after_probe,
        block_reason,
        blocking_reset_at,
        initial_decision,
        initial_reason,
        final_blocked: final_reason != 0,
        final_reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_watchdog_preserves_budget_and_compact_affinity() {
        assert_eq!(recovery_epoch_pending(0, true, true, false, 0), Ok(true));
        assert_eq!(recovery_epoch_pending(0, true, false, false, 0), Ok(false));
        assert_eq!(recovery_epoch_pending(0, false, false, true, 0), Ok(true));
        assert_eq!(recovery_epoch_pending(1, false, false, false, 0), Ok(true));
        assert_eq!(recovery_epoch_pending(0, false, true, false, 0), Ok(false));
        for route in 0..=3 {
            assert_eq!(
                recovery_epoch_pending(0, true, true, false, route),
                Ok(route != 3)
            );
            assert_eq!(
                recovery_epoch_pending(1, true, true, false, route),
                Ok(true)
            );
        }
        assert_eq!(
            recovery_epoch_pending(0, true, true, false, 4),
            Err(KernelError::InvalidInput)
        );

        assert_eq!(recovery_watchdog_budget_ms(300_000, 30_000), Ok(300_000));
        assert_eq!(recovery_watchdog_budget_ms(250, 5_000), Ok(5_000));
        assert_eq!(
            recovery_watchdog_budget_ms(0, 0),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            compact_recovery_unpinned(false, false, false, false),
            Ok(true)
        );
        for facts in [
            (true, false, false, false),
            (false, true, false, false),
            (false, false, true, false),
            (false, false, false, true),
        ] {
            assert_eq!(
                compact_recovery_unpinned(facts.0, facts.1, facts.2, facts.3),
                Ok(false)
            );
        }
    }

    #[test]
    fn precommit_budget_rounds_up_and_only_expires_after_an_attempt() {
        let plan = precommit_budget_plan(false, false, 3, 10, 5, 20, 7, 30, 2, 2).unwrap();
        assert_eq!(
            plan,
            PrecommitBudgetPlan {
                attempt_limit: 4,
                budget_ms: 14,
            }
        );
        assert_eq!(precommit_budget_exhausted(0, 14, 4, 14), Ok(false));
        assert_eq!(precommit_budget_exhausted(1, 13, 4, 14), Ok(false));
        assert_eq!(precommit_budget_exhausted(1, 14, 4, 14), Ok(true));
        assert_eq!(precommit_budget_exhausted(4, 0, 4, 14), Ok(true));

        let capped =
            precommit_budget_plan(true, true, 1, 1, 1, u64::MAX, 1, 1, usize::MAX, usize::MAX)
                .unwrap();
        assert_eq!(
            capped,
            PrecommitBudgetPlan {
                attempt_limit: usize::MAX,
                budget_ms: u64::MAX,
            }
        );
    }

    #[test]
    fn quota_snapshot_distinguishes_expired_holds_from_other_active_holds() {
        let input = QuotaSnapshotPlanInput {
            five_hour_status: 3,
            five_hour_remaining: 0,
            five_hour_reset_at: 5,
            weekly_status: 4,
            weekly_remaining: -99,
            weekly_reset_at: i64::MAX,
            route_kind: 0,
            checked_at: 5,
            now: 5,
            stale_grace_seconds: 10,
        };
        assert_eq!(
            quota_snapshot_plan(input).unwrap(),
            QuotaSnapshotPlan {
                five_hour_status: 0,
                five_hour_remaining: 100,
                five_hour_reset_at: 5,
                weekly_status: 0,
                weekly_remaining: 100,
                weekly_reset_at: i64::MAX,
                route_band: 0,
                hold_active: false,
                hold_expired: true,
                usable: false,
            }
        );
        let active = quota_snapshot_plan(QuotaSnapshotPlanInput {
            weekly_status: 3,
            weekly_remaining: 0,
            weekly_reset_at: 6,
            ..input
        })
        .unwrap();
        assert!(active.hold_active && active.hold_expired && active.usable);
        assert_eq!(active.route_band, 3);
    }

    fn compact_retry_input(stage: CompactRetryStage) -> CompactRetryDecisionInput<'static> {
        CompactRetryDecisionInput {
            stage,
            overload: false,
            auto_redeemed: false,
            owner_retry_used: false,
            quota_fallback_available: None,
            committed: false,
            candidate_profile: "candidate",
            current_profile: "current",
            compact_followup_profile: None,
            previous_response_profile: None,
            session_profile: None,
        }
    }

    #[test]
    fn compact_retry_stages_preserve_reason_affinity_and_exhaustion() {
        let mut input = compact_retry_input(CompactRetryStage::Start);
        assert_eq!(
            compact_retry_decision(input),
            Ok(CompactRetryDecision {
                action: CompactRetryAction::TryAutoRedeem,
                reason: CompactRetryReason::Quota,
            })
        );

        input.stage = CompactRetryStage::AfterAutoRedeem;
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::MarkRetryBackoff
        );

        input.stage = CompactRetryStage::Start;
        input.overload = true;
        input.compact_followup_profile = Some(input.candidate_profile);
        assert_eq!(
            compact_retry_decision(input),
            Ok(CompactRetryDecision {
                action: CompactRetryAction::RetryOwnerOverload,
                reason: CompactRetryReason::Overload,
            })
        );

        input.stage = CompactRetryStage::AfterBackoff;
        input.compact_followup_profile = None;
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::RotateOverload
        );
        input.session_profile = Some(input.candidate_profile);
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::RecoverHardAffinity
        );

        input = compact_retry_input(CompactRetryStage::AfterBackoff);
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::CheckQuotaFallback
        );
        input.stage = CompactRetryStage::AfterQuotaFallback;
        input.quota_fallback_available = Some(false);
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::ReturnQuotaExhausted
        );
        input.quota_fallback_available = Some(true);
        input.compact_followup_profile = Some(input.candidate_profile);
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::RecoverHardAffinity
        );
        input.stage = CompactRetryStage::AfterAffinityRecovery;
        input.quota_fallback_available = None;
        input.previous_response_profile = Some(input.candidate_profile);
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::ReturnAffinityFailure
        );
        input.previous_response_profile = None;
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::ReleaseQuotaState
        );
        input.stage = CompactRetryStage::AfterAffinityRelease;
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::ReturnAffinityFailure
        );
        input.session_profile = None;
        input.compact_followup_profile = None;
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::RotateQuota
        );
        input.committed = true;
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::ReturnCommitted
        );
    }

    #[test]
    fn compact_retry_owner_profile_matches_are_decided_at_the_kernel_boundary() {
        let mut input = compact_retry_input(CompactRetryStage::Start);
        input.overload = true;
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::MarkRetryBackoff
        );

        input.current_profile = input.candidate_profile;
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::RetryOwnerOverload
        );
        input.current_profile = "current";
        input.compact_followup_profile = Some(input.candidate_profile);
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::RetryOwnerOverload
        );
        input.compact_followup_profile = None;
        input.previous_response_profile = Some(input.candidate_profile);
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::RetryOwnerOverload
        );
        input.previous_response_profile = None;
        input.session_profile = Some(input.candidate_profile);
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::RetryOwnerOverload
        );

        input.stage = CompactRetryStage::AfterBackoff;
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::RecoverHardAffinity
        );
        input.overload = false;
        input.stage = CompactRetryStage::AfterAffinityRecovery;
        input.session_profile = None;
        input.previous_response_profile = Some(input.candidate_profile);
        assert_eq!(
            compact_retry_decision(input).unwrap().action,
            CompactRetryAction::ReturnAffinityFailure
        );
    }

    #[test]
    fn compact_retry_validates_fallback_observations_at_the_correct_stage() {
        let mut input = compact_retry_input(CompactRetryStage::AfterQuotaFallback);
        assert_eq!(
            compact_retry_decision(input),
            Err(KernelError::InvalidInput)
        );
        input.quota_fallback_available = Some(true);
        input.overload = true;
        assert_eq!(
            compact_retry_decision(input),
            Err(KernelError::InvalidInput)
        );
        input.stage = CompactRetryStage::Start;
        input.overload = false;
        input.committed = true;
        assert_eq!(
            compact_retry_decision(input),
            Err(KernelError::InvalidInput)
        );
    }
}

#[cfg(test)]
#[path = "quota_decisions_affinity_tests.rs"]
mod affinity_tests;

/// Absolute recovery watchdog budget, independent from per-attempt selection.
pub fn recovery_watchdog_budget_ms(
    stream_idle_ms: u64,
    recovery_epoch_ms: u64,
) -> Result<u64, KernelError> {
    let budget = stream_idle_ms.max(recovery_epoch_ms);
    if budget == 0 {
        return Err(KernelError::InvalidInput);
    }
    Ok(budget)
}

/// A session identifier alone is not hard affinity after owner release.
pub fn compact_recovery_unpinned(
    previous_response_present: bool,
    turn_state_present: bool,
    compact_owner_present: bool,
    session_owner_present: bool,
) -> Result<bool, KernelError> {
    Ok(!(previous_response_present
        || turn_state_present
        || compact_owner_present
        || session_owner_present))
}

/// Waiting through one capped cooldown epoch cannot exhaust an eligible pool.
pub fn recovery_epoch_pending(
    recovered_profiles: usize,
    eligible_profile_present: bool,
    request_watchdog_active: bool,
    force_reselection: bool,
    route_kind: u8,
) -> Result<bool, KernelError> {
    if route_kind > 3 {
        return Err(KernelError::InvalidInput);
    }
    // Ordinary unary calls keep finite retry behavior even with a live watchdog.
    Ok(recovered_profiles > 0
        || force_reselection
        || (request_watchdog_active && eligible_profile_present && route_kind != 3))
}
