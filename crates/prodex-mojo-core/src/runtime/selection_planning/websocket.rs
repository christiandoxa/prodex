use super::super::{
    CONTINUATION_WEBSOCKET_INVALID_PREVIOUS_RESPONSE_PLAN, continuation_status_transition,
};
use super::{MojoError, prodex_runtime_websocket_response_plan_v1};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebsocketInvalidPreviousResponseAction {
    PassThrough,
    FullContextRetry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebsocketChainReuseReason {
    UpstreamReconnect,
    BoundProfileAffinity,
    UnboundPreviousResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebsocketInvalidPreviousResponsePlan {
    pub recovery_signal: bool,
    pub crossed_transport_generation: bool,
    pub chain_reuse_reason: WebsocketChainReuseReason,
    pub action: WebsocketInvalidPreviousResponseAction,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WebsocketResponsePlanInput {
    pub reuse_existing_session: bool,
    pub request_previous_response_present: bool,
    pub request_session_present: bool,
    pub request_turn_state_present: bool,
    pub turn_state_override_present: bool,
    pub promote_committed_profile: bool,
    pub bound_profile_present: bool,
    pub turn_state_profile_present: bool,
    pub compact_followup_profile_present: bool,
    pub bound_session_profile_present: bool,
    pub direct_fallback_reason: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebsocketResponsePlan {
    pub hold_promotion_allowed: bool,
    pub transport_retry_allowed: bool,
    pub committed_profile_promotion_allowed: bool,
    pub reset_retry_index_on_local_block: bool,
}
/// Applies continuation-status precedence to an invalid WebSocket response id.
pub fn websocket_invalid_previous_response_recovery_plan(
    previous_response_present: bool,
    session_present: bool,
    owner_matches: bool,
    owner_generation_present: bool,
    owner_generation_matches: bool,
    recovery_available: bool,
    stream_committed: bool,
) -> Result<WebsocketInvalidPreviousResponsePlan, MojoError> {
    let output = continuation_status_transition::<5>(
        CONTINUATION_WEBSOCKET_INVALID_PREVIOUS_RESPONSE_PLAN,
        &[
            i64::from(previous_response_present),
            i64::from(session_present),
            i64::from(owner_matches),
            i64::from(owner_generation_present),
            i64::from(owner_generation_matches),
            i64::from(recovery_available),
            i64::from(stream_committed),
        ],
    )?;
    let chain_reuse_reason = match output[2] {
        0 => WebsocketChainReuseReason::UpstreamReconnect,
        1 => WebsocketChainReuseReason::BoundProfileAffinity,
        2 => WebsocketChainReuseReason::UnboundPreviousResponse,
        _ => return Err(MojoError::InvalidOutput),
    };
    let action = match output[0] {
        0 => WebsocketInvalidPreviousResponseAction::PassThrough,
        1 => WebsocketInvalidPreviousResponseAction::FullContextRetry,
        _ => return Err(MojoError::InvalidOutput),
    };
    Ok(WebsocketInvalidPreviousResponsePlan {
        recovery_signal: output[3] == 1,
        crossed_transport_generation: output[1] == 1,
        chain_reuse_reason,
        action,
    })
}

pub fn websocket_response_plan(
    input: WebsocketResponsePlanInput,
) -> Result<WebsocketResponsePlan, MojoError> {
    if !(0..=1).contains(&input.direct_fallback_reason) {
        return Err(MojoError::InvalidInput);
    }
    let mut output = [0_i64; 4];
    let status = unsafe {
        prodex_runtime_websocket_response_plan_v1(
            i64::from(input.reuse_existing_session),
            i64::from(input.request_previous_response_present),
            i64::from(input.request_session_present),
            i64::from(input.request_turn_state_present),
            i64::from(input.turn_state_override_present),
            i64::from(input.promote_committed_profile),
            i64::from(input.bound_profile_present),
            i64::from(input.turn_state_profile_present),
            i64::from(input.compact_followup_profile_present),
            i64::from(input.bound_session_profile_present),
            input.direct_fallback_reason,
            output.as_mut_ptr(),
        )
    };
    if status != 0 || output.iter().any(|value| !matches!(value, 0 | 1)) {
        return Err(MojoError::InvalidOutput);
    }
    Ok(WebsocketResponsePlan {
        hold_promotion_allowed: output[0] == 1,
        transport_retry_allowed: output[1] == 1,
        committed_profile_promotion_allowed: output[2] == 1,
        reset_retry_index_on_local_block: output[3] == 1,
    })
}
