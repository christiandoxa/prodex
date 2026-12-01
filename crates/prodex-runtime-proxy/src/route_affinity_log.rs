use std::fmt::Write;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RuntimeResponseRouteAffinityPresence {
    pub previous_response_id_present: bool,
    pub request_turn_state_present: bool,
    pub request_session_id_present: bool,
    pub explicit_request_session_id_present: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RuntimeResponseRouteAffinityLogContext<'a> {
    pub request_id: u64,
    pub websocket_session_id: Option<u64>,
    pub reason: &'a str,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RuntimeResponseRouteAffinityLogState<'a> {
    pub bound_session_profile: Option<&'a str>,
    pub compact_followup_profile: Option<(&'a str, &'a str)>,
    pub compact_session_profile: Option<&'a str>,
    pub session_profile: Option<&'a str>,
    pub pinned_profile: Option<&'a str>,
}

pub fn runtime_response_route_affinity_log_prefix(
    context: RuntimeResponseRouteAffinityLogContext<'_>,
) -> String {
    let request = context.request_id;
    match context.websocket_session_id {
        Some(session) => format!("request={request} websocket_session={session}"),
        None => format!("request={request} transport=http"),
    }
}

fn render_affinity_recompute(
    context: RuntimeResponseRouteAffinityLogContext<'_>,
    presence: RuntimeResponseRouteAffinityPresence,
    event: &str,
) -> String {
    let RuntimeResponseRouteAffinityPresence {
        previous_response_id_present,
        request_turn_state_present,
        request_session_id_present,
        explicit_request_session_id_present,
    } = presence;
    let prefix = runtime_response_route_affinity_log_prefix(context);
    let reason = context.reason;
    format!(
        "{prefix} {event} reason={reason} previous_response_id_present={previous_response_id_present} request_turn_state_present={request_turn_state_present} request_session_id_present={request_session_id_present} explicit_session_id_present={explicit_request_session_id_present}"
    )
}

pub fn runtime_response_route_affinity_recompute_log_message(
    context: RuntimeResponseRouteAffinityLogContext<'_>,
    presence: RuntimeResponseRouteAffinityPresence,
) -> String {
    render_affinity_recompute(context, presence, "route_affinity_recompute")
}

pub fn runtime_response_route_affinity_recompute_result_log_message(
    context: RuntimeResponseRouteAffinityLogContext<'_>,
    presence: RuntimeResponseRouteAffinityPresence,
    affinity: RuntimeResponseRouteAffinityLogState<'_>,
) -> String {
    let mut message =
        render_affinity_recompute(context, presence, "route_affinity_recompute_result");
    let RuntimeResponseRouteAffinityLogState {
        bound_session_profile,
        compact_followup_profile,
        compact_session_profile,
        session_profile,
        pinned_profile,
    } = affinity;
    let _ = write!(
        message,
        " bound_session_profile={bound_session_profile:?} compact_followup_profile={compact_followup_profile:?} compact_session_profile={compact_session_profile:?} session_profile={session_profile:?} pinned_profile={pinned_profile:?}"
    );
    message
}

pub fn runtime_response_route_affinity_compact_followup_owner_log_messages(
    context: RuntimeResponseRouteAffinityLogContext<'_>,
    affinity: RuntimeResponseRouteAffinityLogState<'_>,
) -> Vec<String> {
    let prefix = runtime_response_route_affinity_log_prefix(context);
    let session_owner = affinity
        .compact_session_profile
        .map(|profile| (profile, "session_id"));
    affinity
        .compact_followup_profile
        .into_iter()
        .chain(session_owner)
        .map(|(profile, source)| {
            format!("{prefix} compact_followup_owner profile={profile} source={source}")
        })
        .collect()
}

#[cfg(test)]
#[path = "../tests/src/route_affinity_log.rs"]
mod tests;
