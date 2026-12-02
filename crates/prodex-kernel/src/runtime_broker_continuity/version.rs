use super::{
    BrokerBinaryIdentityView, BrokerVersionGuardOutcome, BrokerVersionGuardPlan, KernelError,
    binary_identity_matches, binary_identity_present, binary_identity_replacement_reason,
    binary_identity_version_mismatch,
};

pub fn version_guard_plan(
    process_alive: bool,
    current_binary: BrokerBinaryIdentityView<'_>,
    current_version: BrokerBinaryIdentityView<'_>,
    observed: BrokerBinaryIdentityView<'_>,
    active_requests: usize,
    live_leases: usize,
) -> Result<BrokerVersionGuardPlan, KernelError> {
    let use_version_identity = binary_identity_version_mismatch(current_version, observed)?;
    let current = if use_version_identity {
        current_version
    } else {
        current_binary
    };
    let (outcome, replacement_reason) = if !process_alive
        || (binary_identity_present(observed)? && binary_identity_matches(current, observed)?)
    {
        (BrokerVersionGuardOutcome::Compatible, None)
    } else if active_requests > 0 || live_leases > 0 {
        (BrokerVersionGuardOutcome::DeferredActiveRequests, None)
    } else {
        (
            BrokerVersionGuardOutcome::Replaced,
            Some(binary_identity_replacement_reason(current, observed)?),
        )
    };
    Ok(BrokerVersionGuardPlan {
        outcome,
        use_version_identity,
        replacement_reason,
    })
}

pub fn parse_prodex_version(output: &str) -> Result<Option<&str>, KernelError> {
    let mut fields = output
        .split(|character| matches!(character, '\t'..='\r' | ' '))
        .filter(|field| !field.is_empty());
    if fields.next() != Some("prodex") {
        return Ok(None);
    }
    Ok(fields.next())
}
