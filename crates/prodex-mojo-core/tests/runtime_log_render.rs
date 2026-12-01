#![cfg(feature = "mojo-rich")]

use prodex_mojo_core::log::{
    CHAIN_LOG_DEAD_UPSTREAM, CHAIN_LOG_RETRIED_OWNER, ChainLogRenderInput, render_chain_log,
};

#[test]
fn chain_mojo_abi_preserves_retry_and_missing_value_branches() {
    assert_eq!(
        render_chain_log(ChainLogRenderInput {
            operation: CHAIN_LOG_RETRIED_OWNER,
            request_id: 7,
            transport: "websocket",
            route: "responses",
            websocket_session: Some(42),
            profile: "work",
            previous_response_id: Some("resp_123"),
            reason: "transport_backoff",
            via: Some("previous_response"),
            detail: "125",
            detail_present: true,
        })
        .unwrap(),
        "request=7 transport=websocket route=responses websocket_session=42 chain_retried_owner profile=work previous_response_id=resp_123 delay_ms=125 reason=transport_backoff via=previous_response"
    );
    assert_eq!(
        render_chain_log(ChainLogRenderInput {
            operation: CHAIN_LOG_DEAD_UPSTREAM,
            request_id: 9,
            transport: "http",
            route: "compact",
            websocket_session: None,
            profile: "default",
            previous_response_id: None,
            reason: "previous_response_not_found",
            via: None,
            detail: "",
            detail_present: false,
        })
        .unwrap(),
        "request=9 transport=http route=compact websocket_session=- chain_dead_upstream_confirmed profile=default previous_response_id=- reason=previous_response_not_found via=- event=-"
    );
}
