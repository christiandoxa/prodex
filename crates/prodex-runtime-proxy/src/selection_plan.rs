use std::cmp::Reverse;
use std::collections::BTreeSet;

use crate::{
    RuntimeRouteDecisionReasonKind, RuntimeRouteKind, RuntimeSelectionQuotaPressureBand,
    RuntimeSelectionQuotaSource, RuntimeSelectionQuotaSummary, RuntimeSelectionQuotaWindowStatus,
};

#[path = "selection_prompt_cache.rs"]
mod prompt_cache;
pub(crate) use prompt_cache::PromptCacheAffinity;
pub use prompt_cache::{
    runtime_prompt_cache_affinity_batch, runtime_prompt_cache_affinity_sort_key,
};

pub type RuntimeResponseBackoffSortKey = (usize, i64, i64, i64);
pub type RuntimeResponseQuotaPressureSortKey = (
    u8,
    i64,
    i64,
    i64,
    Reverse<i64>,
    Reverse<i64>,
    Reverse<i64>,
    i64,
    i64,
);

/// The selection-visible state of a profile for one route.
///
/// Quota pressure is intentionally not a state here: positive quota remains available and is
/// ordered by pressure. Only authoritative exhaustion is hard-unusable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeProfileAvailabilityState {
    Ready,
    QuotaExhausted,
    TransientBackoff,
    AuthInvalid,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct RuntimeResponseCandidatePlanInput {
    pub name: String,
    pub order_index: usize,
    pub inflight_count: usize,
    pub health_sort_key: u32,
    pub backoff_sort_key: RuntimeResponseBackoffSortKey,
    pub quota_source: RuntimeSelectionQuotaSource,
    pub quota_summary: RuntimeSelectionQuotaSummary,
    pub auth_failure_active: bool,
    pub provider_priority: usize,
    pub quota_sort_key: RuntimeResponseQuotaPressureSortKey,
    pub in_selection_backoff: bool,
    pub jitter: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct RuntimeResponseCandidatePlanOptions<'a> {
    pub route_kind: RuntimeRouteKind,
    pub inflight_soft_limit: usize,
    pub prompt_cache_key: Option<&'a str>,
    pub prompt_cache_owner_profile: Option<&'a str>,
}

#[cfg(test)]
fn runtime_response_candidate_plan_options<'a>(
    route_kind: RuntimeRouteKind,
    inflight_soft_limit: usize,
    prompt_cache_key: Option<&'a str>,
    prompt_cache_owner_profile: Option<&'a str>,
) -> RuntimeResponseCandidatePlanOptions<'a> {
    RuntimeResponseCandidatePlanOptions {
        route_kind,
        inflight_soft_limit,
        prompt_cache_key,
        prompt_cache_owner_profile,
    }
}

#[derive(Debug, Clone)]
pub struct RuntimeResponseCandidateExecutionPlan {
    pub ready_candidates: Vec<RuntimeResponsePlannedCandidate>,
    pub fallback_candidates: Vec<RuntimeResponsePlannedCandidate>,
}

#[derive(Debug, Clone)]
pub struct RuntimeResponsePlannedCandidate {
    pub name: String,
    pub order_index: usize,
    pub inflight_count: usize,
    pub inflight_soft_limit: usize,
    pub health_sort_key: u32,
    pub backoff_sort_key: RuntimeResponseBackoffSortKey,
    pub quota_source: RuntimeSelectionQuotaSource,
    pub quota_summary: RuntimeSelectionQuotaSummary,
    pub auth_failure_active: bool,
    pub quota_guard_reason: Option<&'static str>,
    pub ready_skip_reason: Option<&'static str>,
    pub fallback_skip_reason: Option<&'static str>,
    pub inflight_soft_limited: bool,
    pub provider_priority: usize,
    pub quota_sort_key: RuntimeResponseQuotaPressureSortKey,
    pub in_selection_backoff: bool,
    pub availability: RuntimeProfileAvailabilityState,
    pub prompt_cache_affinity_sort_key: (u8, u64),
    pub jitter: u64,
}

impl RuntimeResponsePlannedCandidate {
    pub fn ready_skip_reason(&self) -> Option<&'static str> {
        self.ready_skip_reason
    }

    pub fn fallback_skip_reason(&self) -> Option<&'static str> {
        self.fallback_skip_reason
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeOptimisticCurrentCandidateInput<'a> {
    pub current_profile: &'a str,
    pub route_kind: RuntimeRouteKind,
    pub auth_failure_active: bool,
    pub in_selection_backoff: bool,
    pub circuit_open: bool,
    pub health_score: u32,
    pub performance_score: u32,
    pub current_profile_quota_compatible: bool,
    pub has_alternative_quota_compatible_profile: bool,
    pub quota_summary: RuntimeSelectionQuotaSummary,
    pub quota_source: Option<RuntimeSelectionQuotaSource>,
    pub inflight_count: usize,
    pub inflight_soft_limit: usize,
    pub prompt_cache_key: Option<&'a str>,
    pub prompt_cache_owner_profile: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeOptimisticCurrentCandidateDecision {
    Keep,
    Skip(RuntimeOptimisticCurrentCandidateSkip),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeOptimisticCurrentCandidateSkip {
    pub reason: RuntimeRouteDecisionReasonKind,
}

pub type RuntimeOptimisticCurrentCandidateSkipReason = RuntimeRouteDecisionReasonKind;

impl RuntimeOptimisticCurrentCandidateSkip {
    pub fn reason_label(self) -> &'static str {
        self.reason.as_str()
    }

    pub fn include_quota_fields(self) -> bool {
        self.reason != RuntimeRouteDecisionReasonKind::AuthNotQuotaCompatible
    }
}

pub fn runtime_optimistic_current_candidate_decision(
    input: RuntimeOptimisticCurrentCandidateInput<'_>,
) -> RuntimeOptimisticCurrentCandidateDecision {
    use RuntimeRouteDecisionReasonKind as Reason;

    let prefers_live_quota_and_cache = matches!(
        input.route_kind,
        RuntimeRouteKind::Responses | RuntimeRouteKind::Websocket
    );
    let has_alternative = input.has_alternative_quota_compatible_profile;
    let reason = if input.auth_failure_active {
        Reason::AuthFailureBackoff
    } else if input.in_selection_backoff {
        Reason::SelectionBackoff
    } else if input.circuit_open {
        Reason::RouteCircuitOpen
    } else if input.health_score > 0 {
        Reason::ProfileHealth
    } else if input.performance_score > 0 {
        Reason::ProfilePerformance
    } else if has_alternative && input.quota_source.is_none() {
        Reason::QuotaProbeUnavailable
    } else if has_alternative
        && prefers_live_quota_and_cache
        && input.quota_source == Some(RuntimeSelectionQuotaSource::PersistedSnapshot)
    {
        Reason::StalePersistedQuota
    } else if input.quota_summary.route_band == RuntimeSelectionQuotaPressureBand::Exhausted {
        Reason::QuotaExhausted
    } else if has_alternative
        && input.quota_summary.route_band == RuntimeSelectionQuotaPressureBand::Unknown
    {
        Reason::QuotaUnknown
    } else if input.inflight_count >= input.inflight_soft_limit {
        Reason::ProfileInflightSoftLimit
    } else if !input.current_profile_quota_compatible {
        Reason::AuthNotQuotaCompatible
    } else if has_alternative
        && prefers_live_quota_and_cache
        && prompt_cache_key_present(input.prompt_cache_key)
        && input
            .prompt_cache_owner_profile
            .map(str::trim)
            .filter(|owner| !owner.is_empty())
            != Some(input.current_profile)
    {
        Reason::PromptCacheAffinity
    } else {
        return RuntimeOptimisticCurrentCandidateDecision::Keep;
    };
    optimistic_skip(reason)
}

fn optimistic_skip(
    reason: RuntimeRouteDecisionReasonKind,
) -> RuntimeOptimisticCurrentCandidateDecision {
    RuntimeOptimisticCurrentCandidateDecision::Skip(RuntimeOptimisticCurrentCandidateSkip {
        reason,
    })
}

fn prompt_cache_key_present(prompt_cache_key: Option<&str>) -> bool {
    prompt_cache_key
        .map(str::trim)
        .is_some_and(|prompt_cache_key| !prompt_cache_key.is_empty())
}

pub fn build_runtime_response_candidate_execution_plan(
    candidates: Vec<RuntimeResponseCandidatePlanInput>,
    excluded_profiles: &BTreeSet<String>,
    options: RuntimeResponseCandidatePlanOptions<'_>,
) -> RuntimeResponseCandidateExecutionPlan {
    let prompt_cache =
        PromptCacheAffinity::new(options.prompt_cache_key, options.prompt_cache_owner_profile);
    let mut fallback_candidates = candidates
        .into_iter()
        .filter(|candidate| !excluded_profiles.contains(&candidate.name))
        .map(|candidate| plan_candidate(candidate, options.inflight_soft_limit, &prompt_cache))
        .collect::<Vec<_>>();
    let mut ready_candidates = fallback_candidates
        .iter()
        .filter(|candidate| !candidate.in_selection_backoff)
        .cloned()
        .collect::<Vec<_>>();
    let prefer_live_quota = matches!(
        options.route_kind,
        RuntimeRouteKind::Responses | RuntimeRouteKind::Websocket
    );
    let ready_key = |candidate: &RuntimeResponsePlannedCandidate| {
        (
            candidate.provider_priority,
            candidate.quota_sort_key,
            prefer_live_quota
                && candidate.quota_source == RuntimeSelectionQuotaSource::PersistedSnapshot,
            candidate.inflight_count,
            candidate.health_sort_key,
            candidate.prompt_cache_affinity_sort_key,
            candidate.order_index,
            candidate.jitter,
        )
    };
    ready_candidates.sort_by_key(ready_key);
    fallback_candidates.sort_by_key(|candidate| (candidate.backoff_sort_key, ready_key(candidate)));
    RuntimeResponseCandidateExecutionPlan {
        ready_candidates,
        fallback_candidates,
    }
}

fn plan_candidate(
    candidate: RuntimeResponseCandidatePlanInput,
    inflight_soft_limit: usize,
    prompt_cache: &PromptCacheAffinity<'_>,
) -> RuntimeResponsePlannedCandidate {
    use RuntimeProfileAvailabilityState as Availability;
    use RuntimeRouteDecisionReasonKind as Reason;

    let inflight_soft_limited = candidate.inflight_count >= inflight_soft_limit;
    let (availability, quota_guard, ready_skip, fallback_skip) = if candidate.auth_failure_active {
        let reason = Some(Reason::AuthFailureBackoff);
        (Availability::AuthInvalid, None, reason, reason)
    } else if candidate.quota_summary.five_hour.status
        == RuntimeSelectionQuotaWindowStatus::Exhausted
        || candidate.quota_summary.route_band == RuntimeSelectionQuotaPressureBand::Exhausted
    {
        let reason = Some(Reason::QuotaExhaustedBeforeSend);
        (Availability::QuotaExhausted, reason, reason, reason)
    } else if candidate.in_selection_backoff {
        (
            Availability::TransientBackoff,
            None,
            Some(Reason::SelectionBackoff),
            None,
        )
    } else if candidate.quota_summary.five_hour.status == RuntimeSelectionQuotaWindowStatus::Unknown
    {
        (Availability::Unknown, None, None, None)
    } else {
        (Availability::Ready, None, None, None)
    };
    let ready_skip =
        ready_skip.or(inflight_soft_limited.then_some(Reason::ProfileInflightSoftLimit));
    RuntimeResponsePlannedCandidate {
        prompt_cache_affinity_sort_key: prompt_cache.key(&candidate.name),
        name: candidate.name,
        order_index: candidate.order_index,
        inflight_count: candidate.inflight_count,
        inflight_soft_limit,
        health_sort_key: candidate.health_sort_key,
        backoff_sort_key: candidate.backoff_sort_key,
        quota_source: candidate.quota_source,
        quota_summary: candidate.quota_summary,
        auth_failure_active: candidate.auth_failure_active,
        quota_guard_reason: quota_guard.map(Reason::as_str),
        ready_skip_reason: ready_skip.map(Reason::as_str),
        fallback_skip_reason: fallback_skip.map(Reason::as_str),
        inflight_soft_limited,
        provider_priority: candidate.provider_priority,
        quota_sort_key: candidate.quota_sort_key,
        in_selection_backoff: candidate.in_selection_backoff,
        availability,
        jitter: candidate.jitter,
    }
}

#[cfg(test)]
#[path = "../tests/src/selection_plan.rs"]
mod tests;
