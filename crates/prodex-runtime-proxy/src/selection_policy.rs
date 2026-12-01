use std::time::Duration;

use crate::{
    RuntimePreviousResponseFreshFallbackPolicyInput, RuntimePreviousResponseFreshFallbackShape,
    RuntimeRouteKind, runtime_previous_response_fresh_fallback_policy,
};

mod mojo;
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
    prodex_mojo_core::runtime::affinity_binding_conflict(
        prodex_mojo_core::runtime::AffinityBindingConflictInput {
            route_kind: input.route_kind as i64,
            strict_affinity_profile: input.strict_affinity_profile,
            pinned_profile: input.pinned_profile,
            turn_state_profile: input.turn_state_profile,
            session_profile: input.session_profile,
            conflict_profile: prodex_runtime_state::RUNTIME_HARD_BINDING_CONFLICT_PROFILE,
        },
    )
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
    mojo::candidate_no_rotate_affinity(affinity)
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
    mojo::quota_blocked_affinity_release_policy(request)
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
    mojo::websocket_previous_response_reuse_is_nonreplayable(
        previous_response_id.is_some(),
        previous_response_fresh_fallback_used,
        turn_state_override.is_some(),
    )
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
    mojo::has_continuation_priority(
        previous_response_id.is_some(),
        pinned_profile.is_some(),
        request_turn_state.is_some(),
        turn_state_profile.is_some(),
        session_profile.is_some(),
    )
}

pub fn runtime_wait_affinity_owner<'a>(
    strict_affinity_profile: Option<&'a str>,
    pinned_profile: Option<&'a str>,
    turn_state_profile: Option<&'a str>,
    session_profile: Option<&'a str>,
    trusted_previous_response_affinity: bool,
) -> Option<&'a str> {
    mojo::wait_affinity_owner(
        strict_affinity_profile,
        pinned_profile,
        turn_state_profile,
        session_profile,
        trusted_previous_response_affinity,
    )
}

pub fn runtime_noncompact_session_priority_profile<'a>(
    session_profile: Option<&'a str>,
    compact_session_profile: Option<&str>,
) -> Option<&'a str> {
    mojo::noncompact_session_priority_profile(session_profile, compact_session_profile)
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
    mojo::allows_direct_current_profile_fallback(
        previous_response_id.is_some(),
        pinned_profile.is_some(),
        request_turn_state.is_some(),
        turn_state_profile.is_some(),
        session_profile.is_some(),
        saw_inflight_saturation,
        saw_upstream_failure,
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

#[repr(i64)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeAffinityLocalRejection {
    None,
    SelectionBackoff,
    RouteCircuitHalfOpenProbeWait,
}

pub fn runtime_affinity_local_rejection(
    selection_backoff_active: bool,
    half_open_probe_available: bool,
) -> Result<RuntimeAffinityLocalRejection, prodex_mojo_core::MojoError> {
    match prodex_mojo_core::runtime::affinity_local_rejection_plan(
        selection_backoff_active,
        half_open_probe_available,
    )? {
        prodex_mojo_core::runtime::AffinityLocalRejectionPlan::None => {
            Ok(RuntimeAffinityLocalRejection::None)
        }
        prodex_mojo_core::runtime::AffinityLocalRejectionPlan::SelectionBackoff => {
            Ok(RuntimeAffinityLocalRejection::SelectionBackoff)
        }
        prodex_mojo_core::runtime::AffinityLocalRejectionPlan::RouteCircuitHalfOpenProbeWait => {
            Ok(RuntimeAffinityLocalRejection::RouteCircuitHalfOpenProbeWait)
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RuntimeAffinityOutcomeInput {
    pub hard_binding_conflict: bool,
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
    runtime_affinity_outcome_checked(input)
        .expect("Mojo affinity outcome planning returned an invalid result")
}

pub fn runtime_affinity_outcome_checked(
    input: RuntimeAffinityOutcomeInput,
) -> Result<RuntimeAffinityOutcome, prodex_mojo_core::MojoError> {
    let local_rejection = input.local_rejection as i64;
    let plan = prodex_mojo_core::runtime::affinity_outcome_plan(
        prodex_mojo_core::runtime::AffinityOutcomeInput {
            hard_binding_conflict: input.hard_binding_conflict,
            exact_binding_mismatch: input.exact_binding_mismatch,
            profile_usable: input.profile_usable,
            excluded: input.excluded,
            hard_affinity: input.hard_affinity,
            soft_policy_allowed: input.soft_policy_allowed,
            local_rejection,
        },
    )?;
    match plan.action {
        0 => Ok(RuntimeAffinityOutcome::Unavailable {
            reason: prodex_mojo_core::observability::runtime_affinity_unavailable_reason_label(
                plan.reason,
            )?,
            hard: plan.unavailable_hard,
        }),
        1 => Ok(RuntimeAffinityOutcome::SelectHard),
        2 => Ok(RuntimeAffinityOutcome::SelectSoft),
        3 => Ok(RuntimeAffinityOutcome::RejectSoftQuota),
        _ => Err(prodex_mojo_core::MojoError::InvalidOutput),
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
