use super::*;

pub(super) struct RuntimeNoncompactNextActionContext<'a> {
    pub(super) request_id: u64,
    pub(super) shared: &'a RuntimeRotationProxyShared,
    pub(super) request_model_name: Option<&'a str>,
    pub(super) preferred_profile: &'a str,
    pub(super) preferred_is_session: bool,
    pub(super) session_present: bool,
    pub(super) wait_affinity_owner: Option<&'a str>,
    pub(super) loop_state: &'a mut RuntimePrecommitLoopState<tiny_http::ResponseBox>,
}

pub(super) fn runtime_noncompact_next_action(
    context: RuntimeNoncompactNextActionContext<'_>,
) -> Result<RuntimePrecommitLoopAction<String, tiny_http::ResponseBox>> {
    let RuntimeNoncompactNextActionContext {
        request_id,
        shared,
        request_model_name,
        preferred_profile,
        preferred_is_session,
        session_present,
        wait_affinity_owner,
        loop_state,
    } = context;
    let release_revision = runtime_profile_inflight_release_revision(shared);
    let preferred_hard_limited = !preferred_is_session
        && runtime_profile_inflight_hard_limited_for_context(
            shared,
            preferred_profile,
            runtime_route_kind_inflight_context(RuntimeRouteKind::Standard),
        )?;
    if loop_state.excluded_profiles.is_empty() {
        if !preferred_hard_limited {
            runtime_selection_trace_log_direct(
                shared,
                request_id,
                RuntimeRouteKind::Standard,
                request_model_name,
                preferred_profile,
            );
            return Ok(RuntimePrecommitLoopAction::Attempt(
                preferred_profile.to_string(),
            ));
        }
        loop_state.record_inflight_saturation();
        runtime_proxy_log(
            shared,
            runtime_proxy_structured_log_message(
                "profile_inflight_saturated",
                [
                    runtime_proxy_log_field("request", request_id.to_string()),
                    runtime_proxy_log_field("transport", "http"),
                    runtime_proxy_log_field("profile", preferred_profile),
                    runtime_proxy_log_field(
                        "hard_limit",
                        shared
                            .runtime_config
                            .tuning
                            .profile_inflight_hard_limit
                            .to_string(),
                    ),
                ],
            ),
        );
    }

    if let Some(candidate_name) = select_runtime_response_candidate_for_route_with_request(
        shared,
        RuntimeResponseCandidateSelection::fresh(
            &loop_state.excluded_profiles,
            RuntimeRouteKind::Standard,
        ),
        Some(request_id),
        request_model_name,
    )? {
        return runtime_noncompact_candidate_admission(
            RuntimeNoncompactNextActionContext {
                request_id,
                shared,
                request_model_name,
                preferred_profile,
                preferred_is_session,
                session_present,
                wait_affinity_owner,
                loop_state,
            },
            candidate_name,
        );
    }

    let inflight_relieved = matches!(
        runtime_proxy_maybe_wait_for_interactive_inflight_relief(RuntimeInflightReliefWait {
            observed_release_revision: Some(release_revision),
            request_id,
            shared,
            excluded_profiles: &loop_state.excluded_profiles,
            route_kind: RuntimeRouteKind::Standard,
            selection_started_at: &mut loop_state.selection_started_at,
            continuation: session_present,
            wait_affinity_owner,
            selected_profile: None,
        })?,
        RuntimeInflightReliefWaitResult::Relieved
    );
    let remaining_cold_start_profiles = runtime_remaining_sync_probe_cold_start_profiles_for_route(
        shared,
        &loop_state.excluded_profiles,
        RuntimeRouteKind::Standard,
    )?;
    if inflight_relieved {
        return Ok(RuntimePrecommitLoopAction::Continue);
    }
    if !session_present
        && remaining_cold_start_profiles > 0
        && loop_state.claim_cold_start_probe_wait()
    {
        runtime_proxy_log(
            shared,
            format!(
                "request={request_id} transport=http candidate_exhausted_continue route=standard remaining_cold_start_profiles={remaining_cold_start_profiles}"
            ),
        );
        runtime_proxy_probe_refresh_pause(shared, RuntimeRouteKind::Standard);
        return Ok(RuntimePrecommitLoopAction::Continue);
    }
    if !session_present
        && loop_state.maybe_wait_for_transient_recovery(
            request_id,
            shared,
            RuntimeRouteKind::Standard,
        )?
    {
        return Ok(RuntimePrecommitLoopAction::Continue);
    }
    Ok(RuntimePrecommitLoopAction::Return(
        runtime_proxy_final_retryable_http_failure_response(
            loop_state.last_failure.take(),
            loop_state.saw_inflight_saturation,
            false,
        )
        .unwrap_or_else(|| {
            build_runtime_proxy_text_response(503, runtime_proxy_local_selection_failure_message())
        }),
    ))
}

fn runtime_noncompact_candidate_admission(
    context: RuntimeNoncompactNextActionContext<'_>,
    candidate_name: String,
) -> Result<RuntimePrecommitLoopAction<String, tiny_http::ResponseBox>> {
    let RuntimeNoncompactNextActionContext {
        request_id,
        shared,
        session_present,
        wait_affinity_owner,
        loop_state,
        ..
    } = context;
    let candidate_hard_limited = runtime_profile_inflight_hard_limited_for_context(
        shared,
        &candidate_name,
        "standard_http",
    )?;
    if wait_affinity_owner == Some(candidate_name.as_str()) || !candidate_hard_limited {
        return Ok(RuntimePrecommitLoopAction::Attempt(candidate_name));
    }
    runtime_proxy_log(
        shared,
        runtime_proxy_structured_log_message(
            "profile_inflight_saturated",
            [
                runtime_proxy_log_field("request", request_id.to_string()),
                runtime_proxy_log_field("transport", "http"),
                runtime_proxy_log_field("profile", &candidate_name),
                runtime_proxy_log_field(
                    "hard_limit",
                    shared
                        .runtime_config
                        .tuning
                        .profile_inflight_hard_limit
                        .to_string(),
                ),
            ],
        ),
    );
    loop_state.record_inflight_saturation();
    let _ = runtime_proxy_maybe_wait_for_interactive_inflight_relief(RuntimeInflightReliefWait {
        observed_release_revision: None,
        request_id,
        shared,
        excluded_profiles: &loop_state.excluded_profiles,
        route_kind: RuntimeRouteKind::Standard,
        selection_started_at: &mut loop_state.selection_started_at,
        continuation: session_present,
        wait_affinity_owner,
        selected_profile: None,
    })?;
    Ok(RuntimePrecommitLoopAction::Continue)
}
