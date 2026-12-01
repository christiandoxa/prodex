use super::super::{
    CONTINUATION_WEBSOCKET_INVALID_PREVIOUS_RESPONSE_PLAN, continuation_status_transition,
};
use super::MojoError;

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
