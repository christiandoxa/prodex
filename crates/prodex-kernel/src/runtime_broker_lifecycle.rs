use crate::KernelError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerProcessIdentityPlan {
    Absent,
    Proven,
    OwnershipChanged,
    OwnershipUnproven,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerTerminationSignalAction {
    Skip,
    Signal,
    Refuse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerLeaseLifecycleOperation {
    Cleanup,
    Acquire,
    Renew,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerLeaseLifecycleAction {
    Ignore,
    Keep,
    Remove,
    Acquire,
    Renew,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerRegistryProcessAction {
    Keep,
    Remove,
    DiscardStale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerReadinessDecision {
    Wait,
    Ready,
    Timeout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerIdleDecision {
    Wait,
    Reset,
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerTerminationOutcomePlan {
    Cleanup,
    Failure,
    DiscardStale,
}

/// Process observations supplied by the broker host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrokerProcessIdentityInput {
    pub process_absence_proven: bool,
    pub expected_birth_present: bool,
    pub birth_present: bool,
    pub birth_matches: bool,
    pub path_check_enabled: bool,
    pub path_present: bool,
    pub path_matches: bool,
    pub recheck_enabled: bool,
    pub recheck_present: bool,
    pub recheck_matches: bool,
}

pub fn process_identity_plan(
    input: BrokerProcessIdentityInput,
) -> Result<BrokerProcessIdentityPlan, KernelError> {
    if input.process_absence_proven {
        return Ok(BrokerProcessIdentityPlan::Absent);
    }
    let identity_checks = [
        Some((
            input.expected_birth_present && input.birth_present,
            input.birth_matches,
        )),
        input
            .path_check_enabled
            .then_some((input.path_present, input.path_matches)),
        input
            .recheck_enabled
            .then_some((input.recheck_present, input.recheck_matches)),
    ];
    for (present, matches) in identity_checks.into_iter().flatten() {
        if !present {
            return Ok(BrokerProcessIdentityPlan::OwnershipUnproven);
        }
        if !matches {
            return Ok(BrokerProcessIdentityPlan::OwnershipChanged);
        }
    }
    Ok(BrokerProcessIdentityPlan::Proven)
}

pub fn termination_signal_plan(
    identity: BrokerProcessIdentityPlan,
) -> Result<BrokerTerminationSignalAction, KernelError> {
    Ok(match identity {
        BrokerProcessIdentityPlan::Absent => BrokerTerminationSignalAction::Skip,
        BrokerProcessIdentityPlan::Proven => BrokerTerminationSignalAction::Signal,
        BrokerProcessIdentityPlan::OwnershipChanged
        | BrokerProcessIdentityPlan::OwnershipUnproven => BrokerTerminationSignalAction::Refuse,
    })
}

pub fn lease_lifecycle_plan(
    operation: BrokerLeaseLifecycleOperation,
    pid_valid: bool,
    process_absence_proven: bool,
    process_alive: bool,
    active_requests: usize,
    expired: bool,
) -> Result<BrokerLeaseLifecycleAction, KernelError> {
    if !pid_valid {
        return Ok(BrokerLeaseLifecycleAction::Ignore);
    }
    Ok(match operation {
        BrokerLeaseLifecycleOperation::Cleanup
            if active_requests == 0 && (process_absence_proven || expired && !process_alive) =>
        {
            BrokerLeaseLifecycleAction::Remove
        }
        BrokerLeaseLifecycleOperation::Cleanup => BrokerLeaseLifecycleAction::Keep,
        BrokerLeaseLifecycleOperation::Acquire if !process_absence_proven => {
            BrokerLeaseLifecycleAction::Acquire
        }
        BrokerLeaseLifecycleOperation::Renew
            if !process_absence_proven && process_alive && !expired =>
        {
            BrokerLeaseLifecycleAction::Renew
        }
        BrokerLeaseLifecycleOperation::Acquire | BrokerLeaseLifecycleOperation::Renew => {
            BrokerLeaseLifecycleAction::Ignore
        }
    })
}

pub fn registry_process_plan(
    identity: BrokerProcessIdentityPlan,
    _active_requests: usize,
    _live_leases: usize,
) -> Result<BrokerRegistryProcessAction, KernelError> {
    Ok(match identity {
        BrokerProcessIdentityPlan::Absent => BrokerRegistryProcessAction::Remove,
        BrokerProcessIdentityPlan::OwnershipChanged => BrokerRegistryProcessAction::DiscardStale,
        BrokerProcessIdentityPlan::Proven | BrokerProcessIdentityPlan::OwnershipUnproven => {
            BrokerRegistryProcessAction::Keep
        }
    })
}

pub fn readiness_plan(
    registry_present: bool,
    instance_matches: bool,
    health_present: bool,
    health_matches: bool,
    elapsed_ms: u64,
    timeout_ms: u64,
) -> Result<BrokerReadinessDecision, KernelError> {
    if (instance_matches && !registry_present) || (health_matches && !health_present) {
        return Err(KernelError::InvalidOutput);
    }
    Ok(if elapsed_ms >= timeout_ms {
        BrokerReadinessDecision::Timeout
    } else if instance_matches && health_matches {
        BrokerReadinessDecision::Ready
    } else {
        BrokerReadinessDecision::Wait
    })
}

pub fn idle_plan(
    startup_grace_elapsed: bool,
    active_requests: usize,
    live_leases: usize,
    idle_elapsed_seconds: i64,
    idle_grace_seconds: i64,
) -> Result<BrokerIdleDecision, KernelError> {
    if idle_elapsed_seconds < 0 || idle_grace_seconds < 0 {
        return Err(KernelError::InvalidOutput);
    }
    Ok(
        if !startup_grace_elapsed || active_requests > 0 || live_leases > 0 {
            BrokerIdleDecision::Reset
        } else if idle_elapsed_seconds < idle_grace_seconds {
            BrokerIdleDecision::Wait
        } else {
            BrokerIdleDecision::Shutdown
        },
    )
}

pub fn termination_outcome_plan(
    termination_outcome: i64,
) -> Result<BrokerTerminationOutcomePlan, KernelError> {
    match termination_outcome {
        0 | 3 => Ok(BrokerTerminationOutcomePlan::Cleanup),
        1 | 4 => Ok(BrokerTerminationOutcomePlan::Failure),
        2 => Ok(BrokerTerminationOutcomePlan::DiscardStale),
        _ => Err(KernelError::InvalidOutput),
    }
}
