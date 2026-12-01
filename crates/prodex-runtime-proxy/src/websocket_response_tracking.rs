use crate::websocket_message::runtime_responses_websocket_terminal_event_kind;
use crate::{
    RuntimeInspectedWebsocketTextFrame, RuntimeWebsocketRetryInspectionKind,
    runtime_committed_previous_response_not_found, runtime_response_event_is_generation_start,
    runtime_response_ids_should_record, runtime_websocket_terminal_should_reset,
};

pub fn runtime_websocket_precommit_hold_promotion_allowed(
    reuse_existing_session: bool,
    request_previous_response_id: Option<&str>,
    request_session_id: Option<&str>,
    request_turn_state: Option<&str>,
    turn_state_override: Option<&str>,
    promote_committed_profile: bool,
) -> bool {
    prodex_mojo_core::runtime::websocket_response_plan(
        prodex_mojo_core::runtime::WebsocketResponsePlanInput {
            reuse_existing_session,
            request_previous_response_present: request_previous_response_id.is_some(),
            request_session_present: request_session_id.is_some(),
            request_turn_state_present: request_turn_state.is_some(),
            turn_state_override_present: turn_state_override.is_some(),
            promote_committed_profile,
            ..Default::default()
        },
    )
    .expect("Mojo websocket response planning returned an invalid result")
    .hold_promotion_allowed
}

pub fn runtime_websocket_precommit_transport_retry_allowed(
    reuse_existing_session: bool,
    request_previous_response_id: Option<&str>,
    request_turn_state: Option<&str>,
    turn_state_override: Option<&str>,
    promote_committed_profile: bool,
) -> bool {
    prodex_mojo_core::runtime::websocket_response_plan(
        prodex_mojo_core::runtime::WebsocketResponsePlanInput {
            reuse_existing_session,
            request_previous_response_present: request_previous_response_id.is_some(),
            request_turn_state_present: request_turn_state.is_some(),
            turn_state_override_present: turn_state_override.is_some(),
            promote_committed_profile,
            ..Default::default()
        },
    )
    .expect("Mojo websocket retry planning returned an invalid result")
    .transport_retry_allowed
}

pub fn runtime_websocket_precommit_hold_promotion_event_seen(
    inspected: &RuntimeInspectedWebsocketTextFrame,
) -> bool {
    let _ = inspected;
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebsocketPrecommitHoldAction {
    Buffer,
    PromoteEvent,
    PromoteLookahead,
    RejectLimit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebsocketPrecommitHoldInput {
    pub hold_count: u64,
    pub hold_bytes: u64,
    pub frame_bytes: u64,
    pub promotion_allowed: bool,
    pub promotion_event_seen: bool,
    pub hold_promotion_event_seen: bool,
    pub hard_affinity_limit: u64,
    pub lookahead_budget: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebsocketPrecommitHoldPlan {
    pub hold_count: u64,
    pub hold_bytes: u64,
    pub promotion_event_seen: bool,
    pub action: WebsocketPrecommitHoldAction,
}

/// Decide whether to buffer, promote, or reject the next precommit frame.
pub fn precommit_hold_state_plan(input: WebsocketPrecommitHoldInput) -> WebsocketPrecommitHoldPlan {
    let hold_bytes = input.hold_bytes.saturating_add(input.frame_bytes);
    let promotion_event_seen = input.promotion_event_seen || input.hold_promotion_event_seen;
    let action = if !input.promotion_allowed
        && !input.promotion_event_seen
        && hold_bytes > input.hard_affinity_limit
    {
        WebsocketPrecommitHoldAction::RejectLimit
    } else if input.promotion_allowed && hold_bytes >= input.lookahead_budget {
        WebsocketPrecommitHoldAction::PromoteLookahead
    } else if promotion_event_seen {
        WebsocketPrecommitHoldAction::PromoteEvent
    } else {
        WebsocketPrecommitHoldAction::Buffer
    };
    WebsocketPrecommitHoldPlan {
        hold_count: input.hold_count.saturating_add(1),
        hold_bytes,
        promotion_event_seen,
        action,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebsocketResponseFrameKind {
    Text,
    Binary,
    Keepalive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebsocketResponseFrameAction {
    Forward,
    ForwardUncommitted,
    Buffer,
    CommitBuffered,
    Retry(RuntimeWebsocketRetryInspectionKind),
    Keepalive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebsocketResponseFrameInput<'a> {
    pub frame_kind: WebsocketResponseFrameKind,
    pub event_type: Option<&'a str>,
    pub text_nonempty: bool,
    pub committed: bool,
    pub precommit_hold: bool,
    pub promoted_precommit_hold: bool,
    pub retry_kind: Option<RuntimeWebsocketRetryInspectionKind>,
    pub terminal_hint: bool,
    pub realtime_websocket: bool,
    pub generation_started: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebsocketResponseFramePlan {
    pub action: WebsocketResponseFrameAction,
    pub commit: bool,
    pub forward: bool,
    pub terminal: bool,
    pub reset_upstream_socket: bool,
    pub record_response_ids: bool,
    pub generation_start: bool,
    pub committed_previous_response_not_found: bool,
}

/// Plan transport effects for a frame from its borrowed event and inspected facts.
pub fn websocket_response_frame_plan(
    input: WebsocketResponseFrameInput<'_>,
) -> WebsocketResponseFramePlan {
    let mut plan = WebsocketResponseFramePlan {
        action: WebsocketResponseFrameAction::Forward,
        commit: false,
        forward: false,
        terminal: false,
        reset_upstream_socket: false,
        record_response_ids: false,
        generation_start: false,
        committed_previous_response_not_found: false,
    };
    match input.frame_kind {
        WebsocketResponseFrameKind::Keepalive => {
            plan.action = WebsocketResponseFrameAction::Keepalive;
            return plan;
        }
        WebsocketResponseFrameKind::Binary => {
            plan.commit = !input.committed;
            plan.forward = true;
            return plan;
        }
        WebsocketResponseFrameKind::Text => {}
    }

    plan.generation_start =
        !input.generation_started && runtime_response_event_is_generation_start(input.event_type);
    if !input.committed {
        if let Some(retry_kind) = input.retry_kind {
            plan.action = WebsocketResponseFrameAction::Retry(retry_kind);
            return plan;
        }
        if input.precommit_hold {
            plan.action = if input.promoted_precommit_hold {
                WebsocketResponseFrameAction::CommitBuffered
            } else {
                WebsocketResponseFrameAction::Buffer
            };
            plan.commit = input.promoted_precommit_hold;
            return plan;
        }
        if !input.text_nonempty || input.event_type.is_none() {
            plan.action = WebsocketResponseFrameAction::ForwardUncommitted;
            plan.forward = true;
            return plan;
        }
    }

    plan.commit = !input.committed;
    plan.forward = true;
    plan.terminal = input.terminal_hint
        || input
            .event_type
            .is_some_and(runtime_responses_websocket_terminal_event_kind);
    plan.reset_upstream_socket = plan.terminal
        && runtime_websocket_terminal_should_reset(input.event_type, input.realtime_websocket);
    plan.record_response_ids = runtime_response_ids_should_record(input.precommit_hold);
    plan.committed_previous_response_not_found = runtime_committed_previous_response_not_found(
        input.committed,
        input.retry_kind == Some(RuntimeWebsocketRetryInspectionKind::PreviousResponseNotFound),
    );
    plan
}

#[derive(Debug, PartialEq, Eq)]
pub struct WebsocketResponseWaitPlan {
    pub expired: bool,
    pub heartbeat: bool,
    pub wait_ms: u64,
}

/// Bound a transport heartbeat wait by the existing upstream progress deadline.
/// A zero upstream timeout is invalid.
pub fn response_wait_plan(
    upstream_elapsed_ms: u64,
    upstream_timeout_ms: u64,
    heartbeat_elapsed_ms: u64,
) -> Option<WebsocketResponseWaitPlan> {
    const HEARTBEAT_MS: u64 = 1000;
    if upstream_timeout_ms == 0 {
        return None;
    }
    let remaining = upstream_timeout_ms.saturating_sub(upstream_elapsed_ms);
    let expired = remaining == 0;
    let heartbeat_due = heartbeat_elapsed_ms >= HEARTBEAT_MS;
    let heartbeat_wait = if heartbeat_due {
        HEARTBEAT_MS
    } else {
        HEARTBEAT_MS - heartbeat_elapsed_ms
    };
    Some(WebsocketResponseWaitPlan {
        expired,
        heartbeat: !expired && heartbeat_due,
        wait_ms: remaining.min(heartbeat_wait),
    })
}

#[cfg(test)]
#[path = "../tests/src/websocket_response_tracking.rs"]
mod tests;
