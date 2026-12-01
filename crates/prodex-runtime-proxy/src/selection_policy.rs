use std::time::Duration;

use crate::{
    RuntimePreviousResponseFreshFallbackPolicyInput, RuntimePreviousResponseFreshFallbackShape,
    RuntimeRouteKind, runtime_previous_response_fresh_fallback_policy,
};

mod websocket_failure;

pub use prodex_runtime_state::RuntimeQuotaWindowStatus as RuntimeSelectionQuotaWindowStatus;
pub use websocket_failure::*;

pub use prodex_mojo_core::runtime::{
    WebsocketChainReuseReason as RuntimeWebsocketChainReuseReason,
    WebsocketInvalidPreviousResponseAction as RuntimeWebsocketInvalidPreviousResponseAction,
    WebsocketInvalidPreviousResponsePlan as RuntimeWebsocketInvalidPreviousResponsePlan,
};

pub fn runtime_websocket_invalid_previous_response_recovery_plan(
    previous_response_present: bool,
    session_present: bool,
    owner_matches: bool,
    owner_generation_present: bool,
    owner_generation_matches: bool,
    recovery_available: bool,
    stream_committed: bool,
) -> Result<RuntimeWebsocketInvalidPreviousResponsePlan, prodex_mojo_core::MojoError> {
    prodex_mojo_core::runtime::websocket_invalid_previous_response_recovery_plan(
        previous_response_present,
        session_present,
        owner_matches,
        owner_generation_present,
        owner_generation_matches,
        recovery_available,
        stream_committed,
    )
}

#[derive(Clone, Copy, Debug)]
pub struct RuntimeCandidateAffinity<'a> {
    pub route_kind: RuntimeRouteKind,
    pub candidate_name: &'a str,
    pub strict_affinity_profile: Option<&'a str>,
    pub pinned_profile: Option<&'a str>,
    pub turn_state_profile: Option<&'a str>,
    pub session_profile: Option<&'a str>,
    pub trusted_previous_response_affinity: bool,
}

impl<'a> RuntimeCandidateAffinity<'a> {
    pub fn new(
        route_kind: RuntimeRouteKind,
        candidate_name: &'a str,
        strict_affinity_profile: Option<&'a str>,
        pinned_profile: Option<&'a str>,
        turn_state_profile: Option<&'a str>,
        session_profile: Option<&'a str>,
        trusted_previous_response_affinity: bool,
    ) -> Self {
        Self {
            route_kind,
            candidate_name,
            strict_affinity_profile,
            pinned_profile,
            turn_state_profile,
            session_profile,
            trusted_previous_response_affinity,
        }
    }
}

pub fn runtime_candidate_has_hard_affinity(affinity: RuntimeCandidateAffinity<'_>) -> bool {
    runtime_candidate_no_rotate_affinity(affinity).is_some()
}

/// Reports conflicting hard binding owners before runtime candidate selection.
#[derive(Clone, Copy, Debug)]
pub struct RuntimeHardBindingConflictInput<'a> {
    pub route_kind: RuntimeRouteKind,
    pub strict_affinity_profile: Option<&'a str>,
    pub pinned_profile: Option<&'a str>,
    pub turn_state_profile: Option<&'a str>,
    pub session_profile: Option<&'a str>,
}

pub fn runtime_hard_binding_conflict(
    input: RuntimeHardBindingConflictInput<'_>,
) -> Result<bool, prodex_mojo_core::MojoError> {
    let profiles = [
        input.strict_affinity_profile,
        input.pinned_profile,
        input.turn_state_profile,
        if input.route_kind == RuntimeRouteKind::Compact {
            input.session_profile
        } else {
            None
        },
    ];
    validate_affinity_profiles(&profiles)?;
    let mut profiles = profiles.into_iter().flatten();
    Ok(profiles.next().is_some_and(|first| {
        first == prodex_runtime_state::RUNTIME_HARD_BINDING_CONFLICT_PROFILE
            || profiles.any(|profile| profile != first)
    }))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeNoRotateAffinity {
    Strict,
    TurnState,
    TrustedPreviousResponse,
    CompactSession,
}

pub fn runtime_candidate_no_rotate_affinity(
    affinity: RuntimeCandidateAffinity<'_>,
) -> Option<RuntimeNoRotateAffinity> {
    runtime_candidate_no_rotate_affinity_checked(affinity)
        .expect("runtime affinity profile name exceeds 4096 bytes")
}

pub fn runtime_candidate_no_rotate_affinity_checked(
    affinity: RuntimeCandidateAffinity<'_>,
) -> Result<Option<RuntimeNoRotateAffinity>, prodex_mojo_core::MojoError> {
    validate_candidate_affinity_profiles(affinity)?;
    let candidate = Some(affinity.candidate_name);
    let kind = if affinity.strict_affinity_profile == candidate {
        RuntimeNoRotateAffinity::Strict
    } else if affinity.turn_state_profile == candidate {
        RuntimeNoRotateAffinity::TurnState
    } else if affinity.trusted_previous_response_affinity && affinity.pinned_profile == candidate {
        RuntimeNoRotateAffinity::TrustedPreviousResponse
    } else if affinity.route_kind == RuntimeRouteKind::Compact
        && affinity.session_profile == candidate
    {
        RuntimeNoRotateAffinity::CompactSession
    } else {
        return Ok(None);
    };
    Ok(Some(kind))
}

fn validate_candidate_affinity_profiles(
    affinity: RuntimeCandidateAffinity<'_>,
) -> Result<(), prodex_mojo_core::MojoError> {
    validate_affinity_profiles(&[
        Some(affinity.candidate_name),
        affinity.strict_affinity_profile,
        affinity.pinned_profile,
        affinity.turn_state_profile,
        affinity.session_profile,
    ])
}

fn validate_affinity_profiles(
    profiles: &[Option<&str>],
) -> Result<(), prodex_mojo_core::MojoError> {
    if profiles
        .iter()
        .flatten()
        .any(|profile| profile.len() > 4_096)
    {
        return Err(prodex_mojo_core::MojoError::InvalidInput);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeQuotaBlockedAffinityReleasePolicy {
    KeepAffinity,
    ReleaseAffinity,
}

#[derive(Clone, Copy, Debug)]
pub struct RuntimeQuotaBlockedAffinityReleaseRequest<'a> {
    pub affinity: RuntimeCandidateAffinity<'a>,
    pub fresh_fallback_shape: Option<RuntimePreviousResponseFreshFallbackShape>,
}

pub fn runtime_quota_blocked_affinity_release_policy(
    request: RuntimeQuotaBlockedAffinityReleaseRequest<'_>,
) -> RuntimeQuotaBlockedAffinityReleasePolicy {
    let affinity = request.affinity;
    validate_candidate_affinity_profiles(affinity)
        .expect("runtime affinity profile name exceeds 4096 bytes");
    let candidate = Some(affinity.candidate_name);
    if request.fresh_fallback_shape.is_some()
        || affinity.strict_affinity_profile == candidate
        || affinity.turn_state_profile == candidate
        || (affinity.route_kind == RuntimeRouteKind::Compact
            && affinity.session_profile == candidate)
    {
        RuntimeQuotaBlockedAffinityReleasePolicy::KeepAffinity
    } else {
        RuntimeQuotaBlockedAffinityReleasePolicy::ReleaseAffinity
    }
}

pub fn runtime_quota_blocked_affinity_is_releasable(
    affinity: RuntimeCandidateAffinity<'_>,
    fresh_fallback_shape: Option<RuntimePreviousResponseFreshFallbackShape>,
) -> bool {
    matches!(
        runtime_quota_blocked_affinity_release_policy(RuntimeQuotaBlockedAffinityReleaseRequest {
            affinity,
            fresh_fallback_shape,
        }),
        RuntimeQuotaBlockedAffinityReleasePolicy::ReleaseAffinity
    )
}

pub fn runtime_quota_blocked_previous_response_fresh_fallback_allowed(
    previous_response_id: Option<&str>,
    trusted_previous_response_affinity: bool,
    previous_response_fresh_fallback_used: bool,
    fresh_fallback_shape: Option<RuntimePreviousResponseFreshFallbackShape>,
) -> bool {
    runtime_previous_response_fresh_fallback_policy(
        RuntimePreviousResponseFreshFallbackPolicyInput {
            has_previous_response_context: previous_response_id.is_some()
                || trusted_previous_response_affinity
                || previous_response_fresh_fallback_used,
            request_requires_locked_previous_response_affinity: false,
            fresh_fallback_shape,
        },
    )
    .allows_fresh_fallback()
}

pub fn runtime_websocket_previous_response_reuse_is_nonreplayable(
    previous_response_id: Option<&str>,
    previous_response_fresh_fallback_used: bool,
    turn_state_override: Option<&str>,
) -> bool {
    previous_response_id.is_some()
        && !previous_response_fresh_fallback_used
        && turn_state_override.is_none()
}

pub fn runtime_websocket_previous_response_reuse_is_stale_at(
    nonreplayable_previous_response_reuse: bool,
    reuse_terminal_idle: Option<Duration>,
    stale_after: Duration,
) -> bool {
    nonreplayable_previous_response_reuse
        && reuse_terminal_idle.is_some_and(|idle| idle >= stale_after)
}

pub fn runtime_websocket_reuse_watchdog_previous_response_fresh_fallback_allowed(
    request: RuntimeWebsocketReuseWatchdogPreviousResponseFallback<'_>,
) -> bool {
    let profile_matches_bound_owner = request.bound_profile == Some(request.profile_name);
    let profile_matches_pinned_owner = request.pinned_profile == Some(request.profile_name);

    runtime_previous_response_fresh_fallback_policy(
        RuntimePreviousResponseFreshFallbackPolicyInput {
            has_previous_response_context: request.previous_response_id.is_some()
                || request.previous_response_fresh_fallback_used
                || request.trusted_previous_response_affinity
                || profile_matches_bound_owner
                || profile_matches_pinned_owner
                || request.request_turn_state.is_some(),
            request_requires_locked_previous_response_affinity: request
                .request_requires_previous_response_affinity,
            fresh_fallback_shape: request.fresh_fallback_shape,
        },
    )
    .allows_fresh_fallback()
}

#[derive(Clone, Copy)]
pub struct RuntimeWebsocketReuseWatchdogPreviousResponseFallback<'a> {
    pub profile_name: &'a str,
    pub previous_response_id: Option<&'a str>,
    pub previous_response_fresh_fallback_used: bool,
    pub bound_profile: Option<&'a str>,
    pub pinned_profile: Option<&'a str>,
    pub request_requires_previous_response_affinity: bool,
    pub trusted_previous_response_affinity: bool,
    pub request_turn_state: Option<&'a str>,
    pub fresh_fallback_shape: Option<RuntimePreviousResponseFreshFallbackShape>,
}

pub fn runtime_websocket_previous_response_not_found_requires_stale_continuation(
    previous_response_id: Option<&str>,
    has_turn_state_retry: bool,
    request_requires_locked_previous_response_affinity: bool,
    fresh_fallback_shape: Option<RuntimePreviousResponseFreshFallbackShape>,
) -> bool {
    crate::runtime_previous_response_not_found_fallback_policy(
        crate::RuntimePreviousResponseNotFoundFallbackRequest {
            previous_response_id,
            has_turn_state_retry,
            request_requires_locked_previous_response_affinity,
            previous_response_fresh_fallback_used: false,
            fresh_fallback_shape,
        },
    )
    .stale_continuation
}

pub fn runtime_proxy_has_continuation_priority(
    previous_response_id: Option<&str>,
    pinned_profile: Option<&str>,
    request_turn_state: Option<&str>,
    turn_state_profile: Option<&str>,
    session_profile: Option<&str>,
) -> bool {
    previous_response_id.is_some()
        || pinned_profile.is_some()
        || request_turn_state.is_some()
        || turn_state_profile.is_some()
        || session_profile.is_some()
}

pub fn runtime_wait_affinity_owner<'a>(
    strict_affinity_profile: Option<&'a str>,
    pinned_profile: Option<&'a str>,
    turn_state_profile: Option<&'a str>,
    session_profile: Option<&'a str>,
    trusted_previous_response_affinity: bool,
) -> Option<&'a str> {
    validate_affinity_profiles(&[
        strict_affinity_profile,
        pinned_profile,
        turn_state_profile,
        session_profile,
    ])
    .expect("runtime affinity profile name exceeds 4096 bytes");
    strict_affinity_profile
        .or(turn_state_profile)
        .or(pinned_profile.filter(|_| trusted_previous_response_affinity))
        .or(session_profile)
}

pub fn runtime_noncompact_session_priority_profile<'a>(
    session_profile: Option<&'a str>,
    compact_session_profile: Option<&str>,
) -> Option<&'a str> {
    validate_affinity_profiles(&[session_profile, compact_session_profile])
        .expect("runtime affinity profile name exceeds 4096 bytes");
    session_profile.filter(|profile| Some(*profile) != compact_session_profile)
}

pub fn runtime_proxy_allows_direct_current_profile_fallback(
    previous_response_id: Option<&str>,
    pinned_profile: Option<&str>,
    request_turn_state: Option<&str>,
    turn_state_profile: Option<&str>,
    session_profile: Option<&str>,
    saw_inflight_saturation: bool,
    saw_upstream_failure: bool,
) -> bool {
    !saw_inflight_saturation
        && !saw_upstream_failure
        && !runtime_proxy_has_continuation_priority(
            previous_response_id,
            pinned_profile,
            request_turn_state,
            turn_state_profile,
            session_profile,
        )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RuntimeSelectionQuotaWindowSummary {
    pub status: RuntimeSelectionQuotaWindowStatus,
    pub remaining_percent: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RuntimeSelectionQuotaSummary {
    pub five_hour: RuntimeSelectionQuotaWindowSummary,
    pub weekly: RuntimeSelectionQuotaWindowSummary,
    pub route_band: RuntimeSelectionQuotaPressureBand,
}

#[repr(i64)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub enum RuntimeSelectionQuotaPressureBand {
    Healthy = 0,
    Thin = 1,
    Critical = 2,
    Exhausted = 3,
    Unknown = 4,
}

#[repr(i64)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeSelectionQuotaSource {
    LiveProbe,
    PersistedSnapshot,
}

pub fn runtime_selection_quota_pressure_band_reason(
    band: RuntimeSelectionQuotaPressureBand,
) -> &'static str {
    match band {
        RuntimeSelectionQuotaPressureBand::Healthy => "quota_healthy",
        RuntimeSelectionQuotaPressureBand::Thin => "quota_thin",
        RuntimeSelectionQuotaPressureBand::Critical => "quota_critical",
        RuntimeSelectionQuotaPressureBand::Exhausted => "quota_exhausted",
        RuntimeSelectionQuotaPressureBand::Unknown => "quota_unknown",
    }
}

pub fn runtime_quota_precommit_floor_percent_for_route(
    route_kind: RuntimeRouteKind,
    responses_critical_floor_percent: i64,
) -> i64 {
    match route_kind {
        RuntimeRouteKind::Responses | RuntimeRouteKind::Websocket => {
            responses_critical_floor_percent
        }
        RuntimeRouteKind::Compact | RuntimeRouteKind::Standard => 1,
    }
}

pub fn runtime_quota_window_precommit_guard(
    window: RuntimeSelectionQuotaWindowSummary,
    _floor_percent: i64,
) -> bool {
    window.status == RuntimeSelectionQuotaWindowStatus::Exhausted
}

pub fn runtime_quota_precommit_guard_reason(
    summary: RuntimeSelectionQuotaSummary,
    _route_kind: RuntimeRouteKind,
    _responses_critical_floor_percent: i64,
) -> Option<&'static str> {
    (summary.five_hour.status == RuntimeSelectionQuotaWindowStatus::Exhausted)
        .then_some("quota_exhausted_before_send")
}

pub fn runtime_quota_window_usable_for_auto_rotate(
    status: RuntimeSelectionQuotaWindowStatus,
) -> bool {
    matches!(
        status,
        RuntimeSelectionQuotaWindowStatus::Ready
            | RuntimeSelectionQuotaWindowStatus::Thin
            | RuntimeSelectionQuotaWindowStatus::Critical
    )
}

pub fn runtime_quota_summary_allows_soft_affinity(
    summary: RuntimeSelectionQuotaSummary,
    source: Option<RuntimeSelectionQuotaSource>,
) -> bool {
    source.is_some()
        && runtime_quota_window_usable_for_auto_rotate(summary.five_hour.status)
        && runtime_quota_window_usable_for_auto_rotate(summary.weekly.status)
}

pub fn runtime_quota_soft_affinity_rejection_reason(
    summary: RuntimeSelectionQuotaSummary,
    source: Option<RuntimeSelectionQuotaSource>,
) -> &'static str {
    use RuntimeSelectionQuotaWindowStatus::{Exhausted, Unknown};
    if source.is_none() || summary.five_hour.status == Unknown || summary.weekly.status == Unknown {
        "quota_windows_unavailable"
    } else if summary.five_hour.status == Exhausted {
        "quota_exhausted_before_send"
    } else if summary.weekly.status == Exhausted {
        "quota_exhausted"
    } else {
        runtime_selection_quota_pressure_band_reason(summary.route_band)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeAffinityLocalRejection {
    None,
    SelectionBackoff,
    RouteCircuitHalfOpenProbeWait,
}

pub fn runtime_affinity_local_rejection(
    selection_backoff_active: bool,
    half_open_probe_available: bool,
) -> RuntimeAffinityLocalRejection {
    if selection_backoff_active {
        RuntimeAffinityLocalRejection::SelectionBackoff
    } else if !half_open_probe_available {
        RuntimeAffinityLocalRejection::RouteCircuitHalfOpenProbeWait
    } else {
        RuntimeAffinityLocalRejection::None
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RuntimeAffinityOutcomeInput {
    pub exact_binding_mismatch: bool,
    pub profile_usable: bool,
    pub excluded: bool,
    pub hard_affinity: bool,
    pub soft_policy_allowed: bool,
    pub local_rejection: RuntimeAffinityLocalRejection,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeAffinityOutcome {
    Unavailable { reason: &'static str, hard: bool },
    SelectHard,
    SelectSoft,
    RejectSoftQuota,
}

pub fn runtime_affinity_outcome(input: RuntimeAffinityOutcomeInput) -> RuntimeAffinityOutcome {
    let unavailable = if input.exact_binding_mismatch {
        Some("binding_identity_mismatch")
    } else if !input.profile_usable {
        Some("hard_binding_unavailable")
    } else if input.excluded {
        Some("bound_profile_unavailable")
    } else {
        None
    };
    if let Some(reason) = unavailable {
        return RuntimeAffinityOutcome::Unavailable {
            reason,
            hard: input.hard_affinity,
        };
    }
    if input.hard_affinity {
        return RuntimeAffinityOutcome::SelectHard;
    }
    if !input.soft_policy_allowed {
        return RuntimeAffinityOutcome::RejectSoftQuota;
    }
    match input.local_rejection {
        RuntimeAffinityLocalRejection::None => RuntimeAffinityOutcome::SelectSoft,
        RuntimeAffinityLocalRejection::SelectionBackoff => RuntimeAffinityOutcome::Unavailable {
            reason: "selection_backoff",
            hard: false,
        },
        RuntimeAffinityLocalRejection::RouteCircuitHalfOpenProbeWait => {
            RuntimeAffinityOutcome::Unavailable {
                reason: "route_circuit_half_open_probe_wait",
                hard: false,
            }
        }
    }
}

#[repr(i64)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeAffinitySelectionKind {
    Strict,
    Pinned,
    TurnState,
    Session,
}

impl RuntimeAffinitySelectionKind {
    pub fn skip_label(self) -> &'static str {
        prodex_mojo_core::observability::runtime_affinity_selection_kind_label(self as i64)
            .expect("Mojo affinity selection-kind label returned invalid output")
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RuntimeSoftAffinityPolicyInput {
    pub affinity_kind: RuntimeAffinitySelectionKind,
    pub route_kind: RuntimeRouteKind,
    pub quota_summary: RuntimeSelectionQuotaSummary,
    pub quota_source: Option<RuntimeSelectionQuotaSource>,
    pub current_profile_matches_candidate: bool,
    pub has_route_eligible_quota_fallback: bool,
}

pub fn runtime_soft_affinity_rejection_reason(
    input: RuntimeSoftAffinityPolicyInput,
) -> Option<&'static str> {
    use RuntimeAffinitySelectionKind::{Pinned, Session, Strict, TurnState};
    use RuntimeRouteKind::{Compact, Responses, Websocket};

    let summary = input.quota_summary;
    let source = input.quota_source;
    let summary_allows = runtime_quota_summary_allows_soft_affinity(summary, source);
    let allowed = match input.affinity_kind {
        Strict => {
            summary_allows || source.is_none() && matches!(input.route_kind, Responses | Websocket)
        }
        Pinned | TurnState => {
            matches!(
                summary.route_band,
                RuntimeSelectionQuotaPressureBand::Healthy
                    | RuntimeSelectionQuotaPressureBand::Thin
                    | RuntimeSelectionQuotaPressureBand::Critical
            ) && summary.five_hour.status != RuntimeSelectionQuotaWindowStatus::Exhausted
        }
        Session => {
            summary_allows
                || source.is_none()
                    && (input.route_kind == Compact
                        || input.route_kind == Websocket
                            && input.current_profile_matches_candidate
                            && !input.has_route_eligible_quota_fallback)
        }
    };
    if allowed {
        None
    } else if matches!(input.affinity_kind, Pinned | TurnState) {
        Some(runtime_selection_quota_pressure_band_reason(
            summary.route_band,
        ))
    } else {
        Some(runtime_quota_soft_affinity_rejection_reason(
            summary, source,
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeWebsocketQuotaFallbackPlan {
    Ready,
    LastChance,
    Unavailable,
}

pub fn runtime_websocket_quota_fallback_plan(
    route_eligible_fallback: bool,
    has_context_constraint: bool,
) -> RuntimeWebsocketQuotaFallbackPlan {
    if route_eligible_fallback {
        RuntimeWebsocketQuotaFallbackPlan::Ready
    } else if has_context_constraint {
        RuntimeWebsocketQuotaFallbackPlan::Unavailable
    } else {
        RuntimeWebsocketQuotaFallbackPlan::LastChance
    }
}

#[cfg(test)]
#[path = "../tests/src/selection_policy.rs"]
mod tests;
