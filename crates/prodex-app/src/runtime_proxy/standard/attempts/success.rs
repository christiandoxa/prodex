//! Standard-route success forwarding helpers.

use super::{
    RUNTIME_PROXY_COMPACT_BUFFERED_RESPONSE_MAX_BYTES, RuntimeRotationProxyShared,
    RuntimeRouteKind, RuntimeStandardAttempt, await_runtime_proxy_async_task,
    forward_runtime_proxy_response_with_limit, handle_runtime_standard_upstream_error,
    remember_runtime_compact_lineage, remember_runtime_session_id, runtime_proxy_header_value,
    runtime_proxy_log,
};
use anyhow::Result;

pub(super) fn forward_runtime_compact_success_attempt(
    request_id: u64,
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    request_session_id: Option<&str>,
    response: reqwest::Response,
) -> Result<RuntimeStandardAttempt> {
    let response_turn_state = runtime_proxy_header_value(response.headers(), "x-codex-turn-state");
    let response = match await_runtime_proxy_async_task(
        shared,
        "compact_forward_response",
        forward_runtime_proxy_response_with_limit(
            response,
            Vec::new(),
            RUNTIME_PROXY_COMPACT_BUFFERED_RESPONSE_MAX_BYTES,
        ),
    ) {
        Ok(response) => response,
        Err(err) => {
            return handle_runtime_standard_upstream_error(
                shared,
                profile_name,
                RuntimeRouteKind::Compact,
                "compact_forward_response",
                err,
            );
        }
    };
    remember_runtime_session_id(
        shared,
        profile_name,
        request_session_id,
        RuntimeRouteKind::Compact,
    )?;
    remember_runtime_compact_lineage(
        shared,
        profile_name,
        request_session_id,
        response_turn_state.as_deref(),
        RuntimeRouteKind::Compact,
    )?;
    runtime_proxy_log(
        shared,
        format!(
            "request={request_id} transport=http compact_committed_owner profile={profile_name} session={} turn_state={}",
            request_session_id.unwrap_or("-"),
            response_turn_state.as_deref().unwrap_or("-"),
        ),
    );
    Ok(RuntimeStandardAttempt::Success {
        profile_name: profile_name.to_string(),
        response,
    })
}
