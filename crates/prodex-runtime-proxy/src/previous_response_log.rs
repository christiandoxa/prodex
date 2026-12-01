use std::fmt::{Arguments, Write};

use crate::{
    RuntimePreviousResponseFreshFallbackShape, RuntimePreviousResponseNotFoundDecision,
    runtime_previous_response_fresh_fallback_shape_label,
    runtime_previous_response_not_found_observability_outcome,
};

#[derive(Clone, Copy)]
pub struct RuntimePreviousResponseLogContext<'a> {
    pub request_id: u64,
    pub transport: &'a str,
    pub route: &'a str,
    pub websocket_session: Option<u64>,
    pub via: Option<&'a str>,
}

fn render_previous_response_event(
    context: RuntimePreviousResponseLogContext<'_>,
    event: &str,
    fields: Arguments<'_>,
) -> String {
    let mut message = match context.websocket_session {
        Some(session) => format!("request={} websocket_session={session}", context.request_id),
        None => format!(
            "request={} transport={}",
            context.request_id, context.transport
        ),
    };
    let _ = write!(message, " {event} {fields}");
    append_via(&mut message, context.via);
    message
}

fn append_via(message: &mut String, via: Option<&str>) {
    if let Some(via) = via {
        let _ = write!(message, " via={via}");
    }
}

pub fn runtime_previous_response_not_found_log_message(
    context: RuntimePreviousResponseLogContext<'_>,
    profile_name: &str,
    retry_index: usize,
    turn_state: Option<&str>,
) -> String {
    let mut message = format!(
        "request={} transport={} route={}",
        context.request_id, context.transport, context.route
    );
    if let Some(session) = context.websocket_session {
        let _ = write!(message, " websocket_session={session}");
    }
    let _ = write!(
        message,
        " previous_response_not_found profile={profile_name} retry_index={retry_index} replay_turn_state={turn_state:?}"
    );
    append_via(&mut message, context.via);
    message
}

pub fn runtime_previous_response_retry_immediate_log_message(
    context: RuntimePreviousResponseLogContext<'_>,
    profile_name: &str,
    delay_ms: u128,
    reason: &str,
) -> String {
    render_previous_response_event(
        context,
        "previous_response_retry_immediate",
        format_args!("profile={profile_name} delay_ms={delay_ms} reason={reason}"),
    )
}

pub fn runtime_previous_response_stale_continuation_log_message(
    context: RuntimePreviousResponseLogContext<'_>,
    profile_name: &str,
) -> String {
    render_previous_response_event(
        context,
        "stale_continuation",
        format_args!("reason=previous_response_not_found_locked_affinity profile={profile_name}"),
    )
}

pub fn runtime_previous_response_not_found_fresh_fallback_log_message(
    context: RuntimePreviousResponseLogContext<'_>,
    decision: RuntimePreviousResponseNotFoundDecision,
    fresh_fallback_shape: Option<RuntimePreviousResponseFreshFallbackShape>,
    profile_name: &str,
    blocked: bool,
) -> String {
    let outcome =
        runtime_previous_response_not_found_observability_outcome(decision, fresh_fallback_shape)
            .unwrap_or("-");
    let shape = runtime_previous_response_fresh_fallback_shape_label(fresh_fallback_shape);
    let event = if blocked {
        "previous_response_fresh_fallback_blocked"
    } else {
        "previous_response_fresh_fallback"
    };
    render_previous_response_event(
        context,
        event,
        format_args!(
            "reason=previous_response_not_found request_shape={shape} outcome={outcome} profile={profile_name}"
        ),
    )
}

pub fn runtime_previous_response_affinity_released_log_message(
    context: RuntimePreviousResponseLogContext<'_>,
    profile_name: &str,
) -> String {
    render_previous_response_event(
        context,
        "previous_response_affinity_released",
        format_args!("profile={profile_name}"),
    )
}

#[cfg(test)]
#[path = "../tests/src/previous_response_log.rs"]
mod tests;
