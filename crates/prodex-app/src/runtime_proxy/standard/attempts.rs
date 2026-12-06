use super::*;

#[path = "attempts/compact.rs"]
mod compact;
#[path = "attempts/models.rs"]
mod models;
#[path = "attempts/noncompact.rs"]
mod noncompact;
#[path = "attempts/precommit.rs"]
mod precommit;
#[path = "attempts/success.rs"]
mod success;
use models::forward_runtime_standard_success_response;
use precommit::{
    RuntimeStandardPrecommitGuard, runtime_compact_precommit_quota_guard,
    runtime_standard_precommit_quota_guard,
};
use success::forward_runtime_compact_success_attempt;

fn handle_runtime_standard_error_parts(
    request_id: u64,
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    route_kind: RuntimeRouteKind,
    request_session_id: Option<&str>,
    parts: RuntimeHeapTrimmedBufferedResponseParts,
) -> Result<RuntimeStandardAttempt> {
    let status = parts.status;
    let error_policy = parts.precommit_error_policy();
    let retry_after = error_policy.retry_after;
    let previous_response_not_found =
        extract_runtime_proxy_previous_response_message(&parts.body).is_some();
    let token_invalidated = runtime_proxy_body_indicates_token_invalidated(&parts.body);
    let plan = runtime_proxy_crate::runtime_response_forwarding_attempt_plan(
        status,
        error_policy.class,
        error_policy.action,
        previous_response_not_found,
        token_invalidated,
        false,
    );
    let route = runtime_route_kind_label(route_kind);
    if matches!(status, 402 | 403 | 429)
        && !matches!(
            plan,
            runtime_proxy_crate::RuntimeResponseForwardingAttemptPlan::QuotaRetry
        )
    {
        runtime_proxy_log(
            shared,
            format!(
                "request={request_id} transport=http {route}_quota_unclassified profile={profile_name} status={status} body_snippet={}",
                runtime_proxy_body_snippet(&parts.body, 240),
            ),
        );
    }
    let response = build_runtime_proxy_response_from_parts(
        runtime_proxy_translate_previous_response_http_parts(parts),
    );
    Ok(match plan {
        runtime_proxy_crate::RuntimeResponseForwardingAttemptPlan::PreviousResponseNotFound => {
            runtime_proxy_record_continuity_failure_reason(
                shared,
                "stale_continuation",
                "previous_response_not_found",
            );
            runtime_proxy_log(
                shared,
                format!(
                    "request={request_id} transport=http stale_continuation reason=previous_response_not_found route={route} profile={profile_name}"
                ),
            );
            RuntimeStandardAttempt::StaleContinuation { response }
        }
        runtime_proxy_crate::RuntimeResponseForwardingAttemptPlan::AuthFailed => {
            note_runtime_profile_auth_failure(shared, profile_name, route_kind, status);
            RuntimeStandardAttempt::AuthFailed {
                profile_name: profile_name.to_string(),
                response,
            }
        }
        runtime_proxy_crate::RuntimeResponseForwardingAttemptPlan::ProfileUnavailable => {
            RuntimeStandardAttempt::ProfileUnavailable {
                profile_name: profile_name.to_string(),
                response,
            }
        }
        runtime_proxy_crate::RuntimeResponseForwardingAttemptPlan::QuotaRetry => {
            RuntimeStandardAttempt::RetryableFailure {
                profile_name: profile_name.to_string(),
                response,
                overload: false,
            }
        }
        runtime_proxy_crate::RuntimeResponseForwardingAttemptPlan::Overloaded => {
            RuntimeStandardAttempt::RetryableFailure {
                profile_name: profile_name.to_string(),
                response,
                overload: true,
            }
        }
        runtime_proxy_crate::RuntimeResponseForwardingAttemptPlan::RateLimited => {
            RuntimeStandardAttempt::RateLimited {
                profile_name: profile_name.to_string(),
                response,
                retry_after,
            }
        }
        runtime_proxy_crate::RuntimeResponseForwardingAttemptPlan::Success {
            note_auth_failure,
        } => {
            if note_auth_failure {
                note_runtime_profile_auth_failure(shared, profile_name, route_kind, status);
            }
            if matches!(route_kind, RuntimeRouteKind::Standard) {
                remember_runtime_session_id(shared, profile_name, request_session_id, route_kind)?;
            }
            RuntimeStandardAttempt::Success {
                profile_name: profile_name.to_string(),
                response,
            }
        }
    })
}

fn handle_runtime_standard_upstream_error(
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    route_kind: RuntimeRouteKind,
    stage: &'static str,
    err: anyhow::Error,
) -> Result<RuntimeStandardAttempt> {
    note_runtime_profile_transport_failure(shared, profile_name, route_kind, stage, &err);
    if is_runtime_proxy_transport_failure(&err) {
        return Ok(RuntimeStandardAttempt::TransportFailed {
            profile_name: profile_name.to_string(),
            stage,
        });
    }
    Err(err)
}

pub(crate) use compact::attempt_runtime_standard_request;
pub(crate) use noncompact::{
    RuntimeNoncompactAttemptMode, attempt_runtime_noncompact_standard_request,
};
