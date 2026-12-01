mod version;
pub use version::{parse_prodex_version, version_guard_plan};

use crate::MojoError;

const ABI_VERSION: i64 = 1;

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

unsafe extern "C" {
    fn prodex_runtime_broker_registry_store_plan_v1(
        abi_version: i64,
        primary_exists: i64,
        primary_status: i64,
        backup_status: i64,
        primary_current: i64,
        output_address: u64,
    ) -> i64;

    fn prodex_runtime_broker_registry_identity_match_v1(
        abi_version: i64,
        left_address: u64,
        left_length: i64,
        right_address: u64,
        right_length: i64,
    ) -> i64;

    fn prodex_runtime_broker_registry_reuse_plan_v1(
        abi_version: i64,
        registry_upstream_address: u64,
        registry_upstream_length: i64,
        registry_include_code_review: i64,
        registry_upstream_no_proxy: i64,
        registry_smart_context_enabled: i64,
        launch_upstream_address: u64,
        launch_upstream_length: i64,
        launch_include_code_review: i64,
        launch_upstream_no_proxy: i64,
        launch_smart_context_enabled: i64,
        health_present: i64,
        health_matches: i64,
    ) -> i64;

    fn prodex_runtime_broker_startup_grace_seconds_v1(
        abi_version: i64,
        ready_timeout_ms: u64,
        idle_grace_seconds: i64,
    ) -> i64;

    fn prodex_runtime_broker_identity_policy_v1(
        abi_version: i64,
        mode: i64,
        left_flags: i64,
        left_version_address: u64,
        left_version_length: i64,
        left_sha_address: u64,
        left_sha_length: i64,
        right_flags: i64,
        right_version_address: u64,
        right_version_length: i64,
        right_sha_address: u64,
        right_sha_length: i64,
    ) -> i64;

    fn prodex_runtime_broker_guard_plan_v1(
        abi_version: i64,
        process_alive: i64,
        binary_flags: i64,
        binary_version_address: u64,
        binary_version_length: i64,
        binary_sha_address: u64,
        binary_sha_length: i64,
        version_flags: i64,
        version_version_address: u64,
        version_version_length: i64,
        version_sha_address: u64,
        version_sha_length: i64,
        observed_flags: i64,
        observed_version_address: u64,
        observed_version_length: i64,
        observed_sha_address: u64,
        observed_sha_length: i64,
        active_requests: u64,
        live_leases: u64,
        output_address: u64,
    ) -> i64;

    fn prodex_runtime_broker_parse_version_v1(
        abi_version: i64,
        address: u64,
        length: i64,
        output_address: u64,
    ) -> i64;

}

fn ptr(value: &str) -> u64 {
    value.as_ptr() as usize as u64
}

fn length(value: &str) -> Result<i64, MojoError> {
    i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)
}

pub fn effective_score(
    score: u32,
    updated_at: i64,
    now: i64,
    decay_seconds: i64,
) -> Result<u32, MojoError> {
    crate::runtime::profile_health_effective_score(score, updated_at, now, decay_seconds)
}

pub fn stale_verified(
    verified: bool,
    last_not_found_at: Option<i64>,
    last_verified_at: Option<i64>,
    last_touched_at: Option<i64>,
    now: i64,
    stale_verified_seconds: i64,
) -> Result<bool, MojoError> {
    Ok(verified
        && [last_not_found_at, last_verified_at, last_touched_at]
            .into_iter()
            .flatten()
            .max()
            .is_some_and(|last| now.saturating_sub(last) >= stale_verified_seconds))
}

pub fn route_kind(route: &str) -> Result<ContinuityRouteKind, MojoError> {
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
) -> Result<BrokerRegistryStorePlan, MojoError> {
    let mut output = [0_i64; 2];
    let status = unsafe {
        prodex_runtime_broker_registry_store_plan_v1(
            ABI_VERSION,
            i64::from(primary_exists),
            primary_status as i64,
            backup_status as i64,
            i64::from(primary_current),
            output.as_mut_ptr() as usize as u64,
        )
    };
    if status != 0 {
        return Err(MojoError::InvalidOutput);
    }
    let action = match output[0] {
        0 => BrokerRegistryStoreAction::ReadCurrent,
        1 => BrokerRegistryStoreAction::RemoveLegacyArtifacts,
        2 => BrokerRegistryStoreAction::RemoveLegacyBackup,
        _ => return Err(MojoError::InvalidOutput),
    };
    let error_source = match output[1] {
        0 => BrokerRegistryErrorSource::None,
        1 => BrokerRegistryErrorSource::Primary,
        2 => BrokerRegistryErrorSource::Backup,
        _ => return Err(MojoError::InvalidOutput),
    };
    Ok(BrokerRegistryStorePlan {
        action,
        error_source,
    })
}

pub fn registry_instance_matches(left: &str, right: &str) -> Result<bool, MojoError> {
    let output = unsafe {
        prodex_runtime_broker_registry_identity_match_v1(
            ABI_VERSION,
            ptr(left),
            length(left)?,
            ptr(right),
            length(right)?,
        )
    };
    match output {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn registry_reuse_plan(
    input: BrokerRegistryReuseInput<'_>,
) -> Result<BrokerRegistryReuseDecision, MojoError> {
    let output = unsafe {
        prodex_runtime_broker_registry_reuse_plan_v1(
            ABI_VERSION,
            ptr(input.registry_upstream_base_url),
            length(input.registry_upstream_base_url)?,
            i64::from(input.registry_include_code_review),
            i64::from(input.registry_upstream_no_proxy),
            i64::from(input.registry_smart_context_enabled),
            ptr(input.launch_upstream_base_url),
            length(input.launch_upstream_base_url)?,
            i64::from(input.launch_include_code_review),
            i64::from(input.launch_upstream_no_proxy),
            i64::from(input.launch_smart_context_enabled),
            i64::from(input.health_present),
            i64::from(input.health_matches),
        )
    };
    match output {
        0 => Ok(BrokerRegistryReuseDecision::Reuse),
        1 => Ok(BrokerRegistryReuseDecision::LaunchConfigMismatch),
        2 => Ok(BrokerRegistryReuseDecision::MissingMatchingHealth),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn startup_grace_seconds(
    ready_timeout_ms: u64,
    idle_grace_seconds: i64,
) -> Result<i64, MojoError> {
    let output = unsafe {
        prodex_runtime_broker_startup_grace_seconds_v1(
            ABI_VERSION,
            ready_timeout_ms,
            idle_grace_seconds,
        )
    };
    (output >= 0)
        .then_some(output)
        .ok_or(MojoError::InvalidOutput)
}

fn identity_parts(
    identity: BrokerBinaryIdentityView<'_>,
) -> Result<(i64, u64, i64, u64, i64), MojoError> {
    let mut flags = 0_i64;
    let (version_address, version_length) = match identity.version {
        Some(value) => {
            flags |= 1;
            (ptr(value), length(value)?)
        }
        None => (0, 0),
    };
    if identity.path_present {
        flags |= 2;
    }
    let (sha_address, sha_length) = match identity.sha256 {
        Some(value) => {
            flags |= 4;
            (ptr(value), length(value)?)
        }
        None => (0, 0),
    };
    Ok((
        flags,
        version_address,
        version_length,
        sha_address,
        sha_length,
    ))
}

fn identity_policy(
    mode: i64,
    left: BrokerBinaryIdentityView<'_>,
    right: BrokerBinaryIdentityView<'_>,
) -> Result<i64, MojoError> {
    let (left_flags, left_version_address, left_version_length, left_sha_address, left_sha_length) =
        identity_parts(left)?;
    let (
        right_flags,
        right_version_address,
        right_version_length,
        right_sha_address,
        right_sha_length,
    ) = identity_parts(right)?;
    let value = unsafe {
        prodex_runtime_broker_identity_policy_v1(
            ABI_VERSION,
            mode,
            left_flags,
            left_version_address,
            left_version_length,
            left_sha_address,
            left_sha_length,
            right_flags,
            right_version_address,
            right_version_length,
            right_sha_address,
            right_sha_length,
        )
    };
    (value >= 0)
        .then_some(value)
        .ok_or(MojoError::InvalidOutput)
}

fn replacement_reason_from_code(value: i64) -> Result<BrokerReplacementReason, MojoError> {
    match value {
        1 => Ok(BrokerReplacementReason::Sha256Mismatch),
        2 => Ok(BrokerReplacementReason::VersionMismatch),
        3 => Ok(BrokerReplacementReason::IdentityMismatch),
        4 => Ok(BrokerReplacementReason::IdentityUnresolved),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn binary_identity_present(identity: BrokerBinaryIdentityView<'_>) -> Result<bool, MojoError> {
    match identity_policy(
        0,
        identity,
        BrokerBinaryIdentityView {
            version: None,
            sha256: None,
            path_present: false,
        },
    )? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn binary_identity_matches(
    current: BrokerBinaryIdentityView<'_>,
    other: BrokerBinaryIdentityView<'_>,
) -> Result<bool, MojoError> {
    match identity_policy(1, current, other)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn binary_identity_replacement_reason(
    current: BrokerBinaryIdentityView<'_>,
    observed: BrokerBinaryIdentityView<'_>,
) -> Result<BrokerReplacementReason, MojoError> {
    replacement_reason_from_code(identity_policy(2, current, observed)?)
}

pub fn binary_identity_version_mismatch(
    current: BrokerBinaryIdentityView<'_>,
    observed: BrokerBinaryIdentityView<'_>,
) -> Result<bool, MojoError> {
    match identity_policy(3, current, observed)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn health_key_kind(key: &str) -> Result<HealthKeyKind, MojoError> {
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
fn checked_metric_counts<const N: usize>(sums: [u64; N]) -> Result<[usize; N], MojoError> {
    let mut counts = [0; N];
    for (count, sum) in counts.iter_mut().zip(sums) {
        *count = usize::try_from(sum).map_err(|_| MojoError::InvalidOutput)?;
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
