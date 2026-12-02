//! Plan profile recovery from the caller's eligibility decisions and deadlines.

use super::profile_recovery_at;

/// Host-resolved candidate and backoff timestamps for route recovery planning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileRecoveryCandidate {
    pub eligible: bool,
    pub retry_until: Option<i64>,
    pub transport_until: Option<i64>,
    pub circuit_until: Option<i64>,
}

/// Recovered candidates and the earliest per-profile recovery time in a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRecoveryBatchPlan {
    pub can_clear: Vec<bool>,
    pub earliest_recovery_at: Option<i64>,
}

/// Determine which profiles can clear backoff and the earliest pending recovery time.
pub fn profile_recovery_plan_batch(
    inputs: &[ProfileRecoveryCandidate],
    now: i64,
) -> Result<ProfileRecoveryBatchPlan, crate::KernelError> {
    let mut plan = ProfileRecoveryBatchPlan {
        can_clear: Vec::with_capacity(inputs.len()),
        earliest_recovery_at: None,
    };
    for candidate in inputs {
        if !candidate.eligible {
            plan.can_clear.push(false);
            continue;
        }
        let recovery_at = profile_recovery_at(
            candidate.retry_until,
            candidate.transport_until,
            candidate.circuit_until,
            now,
        )?;
        plan.can_clear.push(recovery_at.is_none());
        if let Some(next) = recovery_at {
            plan.earliest_recovery_at = Some(
                plan.earliest_recovery_at
                    .map_or(next, |earliest| earliest.min(next)),
            );
        }
    }
    Ok(plan)
}
