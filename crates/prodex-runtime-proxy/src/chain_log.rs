use std::fmt::{Arguments, Write};

#[derive(Clone, Copy)]
pub struct RuntimeProxyChainLog<'a> {
    pub request_id: u64,
    pub transport: &'a str,
    pub route: &'a str,
    pub websocket_session: Option<u64>,
    pub profile_name: &'a str,
    pub previous_response_id: Option<&'a str>,
    pub reason: &'a str,
    pub via: Option<&'a str>,
}

fn render_chain_event(log: RuntimeProxyChainLog<'_>, kind: &str, fields: Arguments<'_>) -> String {
    let RuntimeProxyChainLog {
        request_id,
        transport,
        route,
        websocket_session,
        profile_name,
        previous_response_id,
        ..
    } = log;
    let mut message =
        format!("request={request_id} transport={transport} route={route} websocket_session=");
    if let Some(session) = websocket_session {
        let _ = write!(message, "{session}");
    } else {
        message.push('-');
    }
    let previous_response_id = previous_response_id.unwrap_or("-");
    let _ = write!(
        message,
        " {kind} profile={profile_name} previous_response_id={previous_response_id} {fields}",
    );
    message
}

pub fn runtime_proxy_chain_retried_owner_log_message(
    log: RuntimeProxyChainLog<'_>,
    delay_ms: u128,
) -> String {
    render_chain_event(
        log,
        "chain_retried_owner",
        format_args!(
            "delay_ms={delay_ms} reason={} via={}",
            log.reason,
            log.via.unwrap_or("-")
        ),
    )
}

pub fn runtime_proxy_chain_dead_upstream_confirmed_log_message(
    log: RuntimeProxyChainLog<'_>,
    event: Option<&str>,
) -> String {
    render_chain_event(
        log,
        "chain_dead_upstream_confirmed",
        format_args!(
            "reason={} via={} event={}",
            log.reason,
            log.via.unwrap_or("-"),
            event.unwrap_or("-")
        ),
    )
}

#[cfg(test)]
#[path = "../tests/src/chain_log.rs"]
mod tests;
