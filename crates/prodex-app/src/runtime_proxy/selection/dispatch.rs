use anyhow::Result;

use super::{
    RuntimeAffinitySelectionDecision, RuntimeAffinitySelectionKind,
    RuntimeResponseCandidateSelection, RuntimeRotationProxyShared,
    next_runtime_previous_response_candidate,
    next_runtime_response_candidate_for_route_with_prompt_cache_key,
    runtime_affinity_selection_decision, runtime_previous_response_hard_binding_is_unusable,
    runtime_proxy_optimistic_current_candidate_for_route_with_selection,
    runtime_selection_trace_log,
};

#[cfg(any(test, feature = "bench-support"))]
pub(crate) fn select_runtime_response_candidate_for_route(
    shared: &RuntimeRotationProxyShared,
    selection: RuntimeResponseCandidateSelection<'_>,
) -> Result<Option<String>> {
    select_runtime_response_candidate_for_route_with_request(shared, selection, None, None)
}

#[cfg(feature = "bench-support")]
pub(crate) fn select_runtime_response_candidate_for_route_without_trace(
    shared: &RuntimeRotationProxyShared,
    selection: RuntimeResponseCandidateSelection<'_>,
) -> Result<Option<String>> {
    let mut affinity_exhausted = false;
    select_runtime_response_candidate_for_route_inner(shared, selection, &mut affinity_exhausted)
}

pub(crate) fn select_runtime_response_candidate_for_route_with_request(
    shared: &RuntimeRotationProxyShared,
    selection: RuntimeResponseCandidateSelection<'_>,
    request_id: Option<u64>,
    requested_model: Option<&str>,
) -> Result<Option<String>> {
    let selection = RuntimeResponseCandidateSelection {
        requested_model,
        ..selection
    };
    let mut trace = runtime_proxy_crate::RuntimeRouteDecisionTraceBuilder::new(
        selection.route_kind.into(),
        requested_model,
    );
    trace.set_resolved_model(requested_model);
    let mut affinity_exhausted = false;
    let result = select_runtime_response_candidate_for_route_inner(
        shared,
        selection,
        &mut affinity_exhausted,
    );
    let (outcome, reason) = match &result {
        Ok(Some(candidate_name)) => {
            trace.mark_selected(candidate_name);
            (
                runtime_proxy_crate::RuntimeRouteDecisionTerminalOutcome::Selected,
                None,
            )
        }
        Ok(None) if affinity_exhausted => (
            runtime_proxy_crate::RuntimeRouteDecisionTerminalOutcome::AffinityExhausted,
            None,
        ),
        Ok(None) => (
            runtime_proxy_crate::RuntimeRouteDecisionTerminalOutcome::NoCandidate,
            None,
        ),
        Err(_) => (
            runtime_proxy_crate::RuntimeRouteDecisionTerminalOutcome::Failed,
            Some(runtime_proxy_crate::RuntimeRouteDecisionReason::known(
                runtime_proxy_crate::RuntimeRouteDecisionReasonKind::SelectionFailed,
            )),
        ),
    };
    let trace = trace.finish(outcome, reason);
    runtime_selection_trace_log(shared, request_id, &trace);
    result
}

fn select_runtime_response_candidate_for_route_inner(
    shared: &RuntimeRotationProxyShared,
    selection: RuntimeResponseCandidateSelection<'_>,
    affinity_exhausted: &mut bool,
) -> Result<Option<String>> {
    for affinity_kind in [
        RuntimeAffinitySelectionKind::Strict,
        RuntimeAffinitySelectionKind::Pinned,
        RuntimeAffinitySelectionKind::TurnState,
    ] {
        match runtime_affinity_selection_decision(shared, selection, affinity_kind)? {
            RuntimeAffinitySelectionDecision::Selected(profile_name) => {
                return Ok(Some(profile_name));
            }
            RuntimeAffinitySelectionDecision::Continue => {}
            RuntimeAffinitySelectionDecision::Exhausted => {
                *affinity_exhausted = true;
                return Ok(None);
            }
        }
    }

    if selection.discover_previous_response_owner {
        if runtime_previous_response_hard_binding_is_unusable(
            shared,
            selection.previous_response_id,
        )? {
            *affinity_exhausted = true;
            return Ok(None);
        }
        return next_runtime_previous_response_candidate(
            shared,
            selection.excluded_profiles,
            selection.previous_response_id,
            selection.route_kind,
        );
    }

    match runtime_affinity_selection_decision(
        shared,
        selection,
        RuntimeAffinitySelectionKind::Session,
    )? {
        RuntimeAffinitySelectionDecision::Selected(profile_name) => return Ok(Some(profile_name)),
        RuntimeAffinitySelectionDecision::Continue => {}
        RuntimeAffinitySelectionDecision::Exhausted => {
            *affinity_exhausted = true;
            return Ok(None);
        }
    }

    if let Some(profile_name) = runtime_proxy_optimistic_current_candidate_for_route_with_selection(
        shared,
        selection.excluded_profiles,
        selection.route_kind,
        selection.prompt_cache_key,
        selection.requested_model,
    )? {
        return Ok(Some(profile_name));
    }

    next_runtime_response_candidate_for_route_with_prompt_cache_key(
        shared,
        selection.excluded_profiles,
        selection.route_kind,
        selection.prompt_cache_key,
        selection.requested_model,
    )
}
