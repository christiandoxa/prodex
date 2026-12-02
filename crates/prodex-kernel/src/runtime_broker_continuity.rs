mod version;
pub use version::{parse_prodex_version, version_guard_plan};

use crate::KernelError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContinuityRouteKind {
    Unknown,
    Responses,
    Compact,
    Websocket,
    Standard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthKeyKind {
    Ignore,
    Route,
    Profile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum BrokerRegistryArtifactStatus {
    NotLegacy = 0,
    ValidLegacy = 1,
    Malformed = 2,
    TooLarge = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerRegistryStoreAction {
    ReadCurrent,
    RemoveLegacyArtifacts,
    RemoveLegacyBackup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerRegistryErrorSource {
    None,
    Primary,
    Backup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrokerRegistryStorePlan {
    pub action: BrokerRegistryStoreAction,
    pub error_source: BrokerRegistryErrorSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerRegistryReuseDecision {
    Reuse,
    LaunchConfigMismatch,
    MissingMatchingHealth,
}

#[derive(Debug, Clone, Copy)]
pub struct BrokerRegistryReuseInput<'a> {
    pub registry_upstream_base_url: &'a str,
    pub registry_include_code_review: bool,
    pub registry_upstream_no_proxy: bool,
    pub registry_smart_context_enabled: bool,
    pub launch_upstream_base_url: &'a str,
    pub launch_include_code_review: bool,
    pub launch_upstream_no_proxy: bool,
    pub launch_smart_context_enabled: bool,
    pub health_present: bool,
    pub health_matches: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct BrokerBinaryIdentityView<'a> {
    pub version: Option<&'a str>,
    pub sha256: Option<&'a str>,
    pub path_present: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerReplacementReason {
    Sha256Mismatch,
    VersionMismatch,
    IdentityMismatch,
    IdentityUnresolved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerVersionGuardOutcome {
    Compatible,
    DeferredActiveRequests,
    Replaced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrokerVersionGuardPlan {
    pub outcome: BrokerVersionGuardOutcome,
    pub use_version_identity: bool,
    pub replacement_reason: Option<BrokerReplacementReason>,
}

pub fn effective_score(
    score: u32,
    updated_at: i64,
    now: i64,
    decay_seconds: i64,
) -> Result<u32, KernelError> {
    crate::runtime::profile_health_effective_score(score, updated_at, now, decay_seconds)
}

pub fn stale_verified(
    verified: bool,
    last_not_found_at: Option<i64>,
    last_verified_at: Option<i64>,
    last_touched_at: Option<i64>,
    now: i64,
    stale_verified_seconds: i64,
) -> Result<bool, KernelError> {
    Ok(verified
        && [last_not_found_at, last_verified_at, last_touched_at]
            .into_iter()
            .flatten()
            .max()
            .is_some_and(|last| now.saturating_sub(last) >= stale_verified_seconds))
}

pub fn route_kind(route: &str) -> Result<ContinuityRouteKind, KernelError> {
    Ok(match route {
        "responses" => ContinuityRouteKind::Responses,
        "compact" => ContinuityRouteKind::Compact,
        "websocket" => ContinuityRouteKind::Websocket,
        "standard" => ContinuityRouteKind::Standard,
        _ => ContinuityRouteKind::Unknown,
    })
}

pub fn registry_store_plan(
    primary_exists: bool,
    primary_status: BrokerRegistryArtifactStatus,
    backup_status: BrokerRegistryArtifactStatus,
    primary_current: bool,
) -> Result<BrokerRegistryStorePlan, KernelError> {
    use BrokerRegistryArtifactStatus::{NotLegacy, TooLarge, ValidLegacy};

    let backup_is_legacy = backup_status == ValidLegacy;
    let action = if backup_is_legacy && primary_status == NotLegacy && primary_current {
        BrokerRegistryStoreAction::RemoveLegacyBackup
    } else if primary_status == ValidLegacy || backup_is_legacy && !primary_exists {
        BrokerRegistryStoreAction::RemoveLegacyArtifacts
    } else {
        BrokerRegistryStoreAction::ReadCurrent
    };
    let error_source = if primary_status == TooLarge {
        BrokerRegistryErrorSource::Primary
    } else if backup_status == TooLarge {
        BrokerRegistryErrorSource::Backup
    } else {
        BrokerRegistryErrorSource::None
    };
    Ok(BrokerRegistryStorePlan {
        action,
        error_source,
    })
}

pub fn registry_instance_matches(left: &str, right: &str) -> Result<bool, KernelError> {
    Ok(left == right)
}

pub fn registry_reuse_plan(
    input: BrokerRegistryReuseInput<'_>,
) -> Result<BrokerRegistryReuseDecision, KernelError> {
    if input.health_matches && !input.health_present {
        return Err(KernelError::InvalidOutput);
    }
    Ok(
        if input.registry_upstream_base_url != input.launch_upstream_base_url
            || input.registry_include_code_review != input.launch_include_code_review
            || input.registry_upstream_no_proxy != input.launch_upstream_no_proxy
            || input.registry_smart_context_enabled != input.launch_smart_context_enabled
        {
            BrokerRegistryReuseDecision::LaunchConfigMismatch
        } else if input.health_matches {
            BrokerRegistryReuseDecision::Reuse
        } else {
            BrokerRegistryReuseDecision::MissingMatchingHealth
        },
    )
}

pub fn startup_grace_seconds(
    ready_timeout_ms: u64,
    idle_grace_seconds: i64,
) -> Result<i64, KernelError> {
    let ready_seconds =
        i64::try_from(ready_timeout_ms.div_ceil(1000)).map_err(|_| KernelError::InvalidOutput)?;
    Ok((ready_seconds + 1).max(idle_grace_seconds))
}

pub fn binary_identity_present(
    identity: BrokerBinaryIdentityView<'_>,
) -> Result<bool, KernelError> {
    Ok(identity.path_present || identity.version.is_some() || identity.sha256.is_some())
}

pub fn binary_identity_matches(
    current: BrokerBinaryIdentityView<'_>,
    other: BrokerBinaryIdentityView<'_>,
) -> Result<bool, KernelError> {
    Ok(match current.sha256.zip(other.sha256) {
        Some((current, other)) => current == other,
        None => current
            .version
            .zip(other.version)
            .is_some_and(|(current, other)| current == other),
    })
}

pub fn binary_identity_replacement_reason(
    current: BrokerBinaryIdentityView<'_>,
    observed: BrokerBinaryIdentityView<'_>,
) -> Result<BrokerReplacementReason, KernelError> {
    Ok(
        if current
            .sha256
            .zip(observed.sha256)
            .is_some_and(|(current, observed)| current != observed)
        {
            BrokerReplacementReason::Sha256Mismatch
        } else if binary_identity_version_mismatch(current, observed)? {
            BrokerReplacementReason::VersionMismatch
        } else if binary_identity_present(observed)? {
            BrokerReplacementReason::IdentityMismatch
        } else {
            BrokerReplacementReason::IdentityUnresolved
        },
    )
}

pub fn binary_identity_version_mismatch(
    current: BrokerBinaryIdentityView<'_>,
    observed: BrokerBinaryIdentityView<'_>,
) -> Result<bool, KernelError> {
    Ok(current
        .version
        .zip(observed.version)
        .is_some_and(|(current, observed)| current != observed))
}

pub fn health_key_kind(key: &str) -> Result<HealthKeyKind, KernelError> {
    Ok(if key.starts_with("__route_health__:") {
        HealthKeyKind::Route
    } else if key.starts_with("__") {
        HealthKeyKind::Ignore
    } else {
        HealthKeyKind::Profile
    })
}

const MAX_CONTINUITY_ROWS: usize = 65_536;

// Each bounded batch fits in u64. Preserve the final conversion on 32-bit hosts.
fn checked_metric_counts<const N: usize>(sums: [u64; N]) -> Result<[usize; N], KernelError> {
    let mut counts = [0; N];
    for (count, sum) in counts.iter_mut().zip(sums) {
        *count = usize::try_from(sum).map_err(|_| KernelError::InvalidOutput)?;
    }
    Ok(counts)
}

#[path = "runtime_broker_continuity/metrics.rs"]
mod metrics;
pub use metrics::{BrokerPreviousResponseContinuityPlan, previous_response_continuity_metrics};

#[path = "runtime_broker_continuity/continuation_metrics.rs"]
mod continuation_metrics;
pub use continuation_metrics::{
    BrokerContinuationMetricRow, BrokerContinuationMetricsPlan, continuation_metrics,
};

#[path = "runtime_broker_lifecycle.rs"]
mod lifecycle;
pub use lifecycle::{
    BrokerIdleDecision, BrokerLeaseLifecycleAction, BrokerLeaseLifecycleOperation,
    BrokerProcessIdentityInput, BrokerProcessIdentityPlan, BrokerReadinessDecision,
    BrokerRegistryProcessAction, BrokerTerminationOutcomePlan, BrokerTerminationSignalAction,
    idle_plan, lease_lifecycle_plan, process_identity_plan, readiness_plan, registry_process_plan,
    termination_outcome_plan, termination_signal_plan,
};

#[cfg(test)]
#[path = "runtime_broker_continuity/tests.rs"]
mod tests;
