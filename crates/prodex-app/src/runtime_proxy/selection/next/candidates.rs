use anyhow::Result;
use std::collections::BTreeSet;

use super::super::{runtime_selection_log_fields_with_quota, runtime_selection_quota_source_label};
use crate::runtime_proxy::{
    RuntimeResponsePlannedCandidate, RuntimeRotationProxyShared, RuntimeRouteKind,
    RuntimeRouteSelectionCatalog, active_profile_selection_order_with_view,
    reserve_runtime_profile_route_circuit_half_open_probe, runtime_best_auto_redeem_profile_name,
    runtime_profile_inflight_hard_limited_for_context, runtime_profile_quota_summary_for_route,
    runtime_proxy_log, runtime_proxy_log_field, runtime_proxy_structured_log_message,
    runtime_quota_source_label, runtime_route_kind_inflight_context, runtime_route_kind_label,
    runtime_route_selection_view, runtime_waitable_candidate_eligible,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RuntimeResponseCandidatePass {
    Ready,
    Fallback,
}

impl RuntimeResponseCandidatePass {
    fn mode(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Fallback => "backoff",
        }
    }

    fn skip_reason(self, candidate: &RuntimeResponsePlannedCandidate) -> Option<&'static str> {
        match self {
            Self::Ready => candidate.ready_skip_reason,
            Self::Fallback => candidate.fallback_skip_reason,
        }
    }
}

pub(super) fn select_runtime_response_candidate(
    shared: &RuntimeRotationProxyShared,
    route_kind: RuntimeRouteKind,
    candidates: Vec<RuntimeResponsePlannedCandidate>,
    pass: RuntimeResponseCandidatePass,
) -> Result<Option<String>> {
    for candidate in candidates {
        if runtime_profile_inflight_hard_limited_for_context(
            shared,
            &candidate.name,
            runtime_route_kind_inflight_context(route_kind),
        )? {
            let reason = "profile_inflight_saturated";
            log_runtime_response_candidate_skip(shared, route_kind, &candidate, pass, reason);
            continue;
        }
        if let Some(reason) = pass.skip_reason(&candidate) {
            log_runtime_response_candidate_skip(shared, route_kind, &candidate, pass, reason);
            continue;
        }
        if !reserve_runtime_profile_route_circuit_half_open_probe(
            shared,
            &candidate.name,
            route_kind,
        )? {
            let reason =
                runtime_proxy_crate::RuntimeRouteDecisionReasonKind::RouteCircuitHalfOpenProbeWait
                    .as_str();
            log_runtime_response_candidate_skip(shared, route_kind, &candidate, pass, reason);
            continue;
        }
        log_runtime_response_candidate_pick(shared, route_kind, &candidate, pass);
        return Ok(Some(candidate.name));
    }
    Ok(None)
}

fn log_runtime_response_candidate_skip(
    shared: &RuntimeRotationProxyShared,
    route_kind: RuntimeRouteKind,
    candidate: &RuntimeResponsePlannedCandidate,
    pass: RuntimeResponseCandidatePass,
    reason: &'static str,
) {
    let mut fields = vec![
        runtime_proxy_log_field("route", runtime_route_kind_label(route_kind)),
        runtime_proxy_log_field("profile", candidate.name.as_str()),
        runtime_proxy_log_field("reason", reason),
        runtime_proxy_log_field("inflight", candidate.inflight_count.to_string()),
    ];
    if pass == RuntimeResponseCandidatePass::Ready && reason == "profile_inflight_soft_limit" {
        fields.push(runtime_proxy_log_field(
            "soft_limit",
            candidate.inflight_soft_limit.to_string(),
        ));
    }
    fields.extend([
        runtime_proxy_log_field("health", candidate.health_sort_key.to_string()),
        runtime_proxy_log_field(
            "quota_source",
            runtime_quota_source_label(candidate.quota_source),
        ),
    ]);
    runtime_proxy_log(
        shared,
        runtime_proxy_structured_log_message(
            "selection_skip_current",
            runtime_selection_log_fields_with_quota(fields, candidate.quota_summary),
        ),
    );
}

fn log_runtime_response_candidate_pick(
    shared: &RuntimeRotationProxyShared,
    route_kind: RuntimeRouteKind,
    candidate: &RuntimeResponsePlannedCandidate,
    pass: RuntimeResponseCandidatePass,
) {
    let mut fields = vec![
        runtime_proxy_log_field("route", runtime_route_kind_label(route_kind)),
        runtime_proxy_log_field("profile", candidate.name.as_str()),
        runtime_proxy_log_field("mode", pass.mode()),
        runtime_proxy_log_field("inflight", candidate.inflight_count.to_string()),
        runtime_proxy_log_field("health", candidate.health_sort_key.to_string()),
    ];
    if pass == RuntimeResponseCandidatePass::Fallback {
        fields.push(runtime_proxy_log_field(
            "backoff",
            format!("{:?}", candidate.backoff_sort_key),
        ));
    }
    fields.extend([
        runtime_proxy_log_field("order", candidate.order_index.to_string()),
        runtime_proxy_log_field(
            "quota_source",
            runtime_quota_source_label(candidate.quota_source),
        ),
    ]);
    runtime_proxy_log(
        shared,
        runtime_proxy_structured_log_message(
            "selection_pick",
            runtime_selection_log_fields_with_quota(fields, candidate.quota_summary),
        ),
    );
}

pub(super) fn select_runtime_cold_start_candidate(
    shared: &RuntimeRotationProxyShared,
    selection_state: &RuntimeRouteSelectionCatalog,
    excluded_profiles: &BTreeSet<String>,
    route_kind: RuntimeRouteKind,
    inflight_soft_limit: usize,
    planned_candidate_count: usize,
) -> Result<Option<String>> {
    for name in active_profile_selection_order_with_view(
        runtime_route_selection_view(selection_state),
        &selection_state.current_profile,
    ) {
        let Some(entry) = selection_state.entry(&name) else {
            continue;
        };
        let eligible = runtime_waitable_candidate_eligible(
            prodex_mojo_core::runtime::WaitableCandidateMode::ColdStart,
            prodex_mojo_core::runtime::WaitableCandidateInput {
                context_allowed: !excluded_profiles.contains(&name),
                auth_compatible: !entry
                    .cached_auth_summary
                    .as_ref()
                    .is_some_and(|auth| !auth.quota_compatible),
                supports_runtime: entry.supports_codex_runtime(),
                cached_probe_present: entry
                    .cached_probe_entry
                    .as_ref()
                    .is_some_and(|probe| probe.result.is_ok()),
                soft_limited: entry.inflight_count >= inflight_soft_limit,
                in_selection_backoff: entry.in_selection_backoff,
                auth_failure_active: entry.auth_failure_active,
                health_penalized: entry.health_sort_key > 0,
                hard_limited: runtime_profile_inflight_hard_limited_for_context(
                    shared,
                    &name,
                    runtime_route_kind_inflight_context(route_kind),
                )?,
                snapshot_blocks: entry.cached_usage_snapshot.is_some(),
                quota_blocked: false,
            },
        )?;
        if !eligible
            || !reserve_runtime_profile_route_circuit_half_open_probe(shared, &name, route_kind)?
        {
            continue;
        }

        runtime_proxy_log(
            shared,
            runtime_proxy_structured_log_message(
                "selection_pick",
                [
                    runtime_proxy_log_field("route", runtime_route_kind_label(route_kind)),
                    runtime_proxy_log_field("profile", name.as_str()),
                    runtime_proxy_log_field("mode", "cold_start"),
                    runtime_proxy_log_field("inflight", entry.inflight_count.to_string()),
                    runtime_proxy_log_field("health", entry.health_sort_key.to_string()),
                    runtime_proxy_log_field("order", planned_candidate_count.to_string()),
                    runtime_proxy_log_field("quota_source", "unknown"),
                ],
            ),
        );
        return Ok(Some(name));
    }
    Ok(None)
}

pub(super) fn select_runtime_auto_redeem_candidate(
    shared: &RuntimeRotationProxyShared,
    excluded_profiles: &BTreeSet<String>,
    route_kind: RuntimeRouteKind,
) -> Result<Option<String>> {
    if let Some(profile) =
        runtime_best_auto_redeem_profile_name(shared, route_kind, excluded_profiles)?
    {
        let (quota_summary, quota_source) =
            runtime_profile_quota_summary_for_route(shared, &profile, route_kind)?;
        runtime_proxy_log(
            shared,
            runtime_proxy_structured_log_message(
                "selection_pick",
                runtime_selection_log_fields_with_quota(
                    [
                        runtime_proxy_log_field("route", runtime_route_kind_label(route_kind)),
                        runtime_proxy_log_field("profile", profile.as_str()),
                        runtime_proxy_log_field("mode", "auto_redeem"),
                        runtime_proxy_log_field(
                            "quota_source",
                            runtime_selection_quota_source_label(quota_source),
                        ),
                    ],
                    quota_summary,
                ),
            ),
        );
        return Ok(Some(profile));
    }
    Ok(None)
}
