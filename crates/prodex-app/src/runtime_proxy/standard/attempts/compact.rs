//! Compact-route upstream attempt orchestration.

use super::*;

pub(crate) fn attempt_runtime_standard_request(
    request_id: u64,
    request: &RuntimeProxyRequest,
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    allow_quota_exhausted_send: bool,
    hard_affinity: bool,
) -> Result<RuntimeStandardAttempt> {
    let request_previous_response_id = runtime_request_previous_response_id(request);
    let request_session_id = runtime_request_session_id(request);
    let request_turn_state = runtime_request_turn_state(request);
    match runtime_compact_precommit_quota_guard(
        request_id,
        shared,
        profile_name,
        allow_quota_exhausted_send,
        request_previous_response_id.is_none()
            && request_session_id.is_none()
            && request_turn_state.is_none(),
        runtime_smart_context_model_name_from_body(&request.body).as_deref(),
    )? {
        RuntimeStandardPrecommitGuard::Continue => {}
        RuntimeStandardPrecommitGuard::RetryWithoutGuard => {
            return attempt_runtime_standard_request(
                request_id,
                request,
                shared,
                profile_name,
                allow_quota_exhausted_send,
                hard_affinity,
            );
        }
        RuntimeStandardPrecommitGuard::Blocked(attempt) => return Ok(attempt),
    }
    let Some(_inflight_guard) = try_acquire_runtime_profile_inflight_guard(
        shared,
        profile_name,
        "compact_http",
        hard_affinity,
    )?
    else {
        return Ok(RuntimeStandardAttempt::ProfileInflightSaturated {
            profile_name: profile_name.to_string(),
        });
    };
    let mut recovery_steps = RuntimeProfileUnauthorizedRecoveryStep::ordered();
    run_runtime_compact_request_loop(
        request_id,
        request,
        shared,
        profile_name,
        request_session_id.as_deref(),
        &mut recovery_steps,
    )
}

fn run_runtime_compact_request_loop(
    request_id: u64,
    request: &RuntimeProxyRequest,
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    request_session_id: Option<&str>,
    recovery_steps: &mut std::array::IntoIter<RuntimeProfileUnauthorizedRecoveryStep, 2>,
) -> Result<RuntimeStandardAttempt> {
    loop {
        let upstream_auth =
            runtime_profile_usage_auth(shared, profile_name).inspect_err(|err| {
                note_runtime_profile_transport_failure(
                    shared,
                    profile_name,
                    RuntimeRouteKind::Compact,
                    "compact_auth_lookup",
                    err,
                );
            })?;
        let upstream_request = request.clone();
        let upstream_shared = shared.clone();
        let upstream_profile_name = profile_name.to_string();
        let response =
            match await_runtime_proxy_async_task(shared, "compact_upstream_request", async move {
                send_runtime_proxy_upstream_request(
                    request_id,
                    upstream_request,
                    &upstream_shared,
                    &upstream_profile_name,
                    None,
                    upstream_auth,
                )
                .await
            }) {
                Ok(response) => response,
                Err(err) => {
                    return handle_runtime_standard_upstream_error(
                        shared,
                        profile_name,
                        RuntimeRouteKind::Compact,
                        "compact_upstream_request",
                        err,
                    );
                }
            };
        if let Some(attempt) = handle_runtime_compact_response(
            request_id,
            shared,
            profile_name,
            request_session_id,
            recovery_steps,
            response,
        )? {
            return Ok(attempt);
        }
    }
}

fn handle_runtime_compact_response(
    request_id: u64,
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    request_session_id: Option<&str>,
    recovery_steps: &mut std::array::IntoIter<RuntimeProfileUnauthorizedRecoveryStep, 2>,
    response: reqwest::Response,
) -> Result<Option<RuntimeStandardAttempt>> {
    if response.status().is_success() {
        return forward_runtime_compact_success_attempt(
            request_id,
            shared,
            profile_name,
            request_session_id,
            response,
        )
        .map(Some);
    }
    handle_runtime_compact_non_success_response(
        request_id,
        shared,
        profile_name,
        recovery_steps,
        response,
    )
}

fn handle_runtime_compact_non_success_response(
    request_id: u64,
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    recovery_steps: &mut std::array::IntoIter<RuntimeProfileUnauthorizedRecoveryStep, 2>,
    response: reqwest::Response,
) -> Result<Option<RuntimeStandardAttempt>> {
    let parts = match await_runtime_proxy_async_task(
        shared,
        "compact_buffer_response",
        buffer_runtime_proxy_async_response_parts(response, Vec::new()),
    ) {
        Ok(parts) => parts,
        Err(err) => {
            return handle_runtime_standard_upstream_error(
                shared,
                profile_name,
                RuntimeRouteKind::Compact,
                "compact_buffer_response",
                err,
            )
            .map(Some);
        }
    };
    if parts.status == 401
        && runtime_try_recover_profile_auth_from_unauthorized_steps(
            request_id,
            shared,
            profile_name,
            RuntimeRouteKind::Compact,
            recovery_steps,
        )
    {
        return Ok(None);
    }
    handle_runtime_standard_error_parts(
        request_id,
        shared,
        profile_name,
        RuntimeRouteKind::Compact,
        None,
        parts,
    )
    .map(Some)
}
