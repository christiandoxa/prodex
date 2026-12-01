use super::*;

pub(super) enum RuntimeWebsocketSessionReadAction {
    Continue,
    Break,
    Return(Result<()>),
}

pub(crate) fn run_runtime_proxy_websocket_session(
    session_id: u64,
    local_socket: &mut RuntimeLocalWebSocket,
    handshake_request: &RuntimeProxyRequest,
    shared: &RuntimeRotationProxyShared,
    realtime_duplex: bool,
) -> Result<()> {
    let mut websocket_session = RuntimeWebsocketSessionState::with_realtime_duplex(realtime_duplex);
    loop {
        match handle_runtime_proxy_websocket_read(
            session_id,
            local_socket,
            handshake_request,
            shared,
            &mut websocket_session,
        )? {
            RuntimeWebsocketSessionReadAction::Continue => {}
            RuntimeWebsocketSessionReadAction::Break => break,
            RuntimeWebsocketSessionReadAction::Return(result) => return result,
        }
    }

    Ok(())
}

fn handle_runtime_proxy_websocket_read(
    session_id: u64,
    local_socket: &mut RuntimeLocalWebSocket,
    handshake_request: &RuntimeProxyRequest,
    shared: &RuntimeRotationProxyShared,
    websocket_session: &mut RuntimeWebsocketSessionState,
) -> Result<RuntimeWebsocketSessionReadAction> {
    let next = websocket_session
        .pending_local_frame
        .take()
        .map(Ok)
        .unwrap_or_else(|| local_socket.read());
    let message = match next {
        Ok(message) => message,
        Err(error) => {
            return handle_runtime_proxy_websocket_read_error(
                session_id,
                shared,
                websocket_session,
                &error,
            );
        }
    };
    handle_runtime_proxy_websocket_frame(
        session_id,
        local_socket,
        handshake_request,
        shared,
        websocket_session,
        message,
    )
}

pub(super) fn handle_runtime_proxy_websocket_frame(
    session_id: u64,
    local_socket: &mut RuntimeLocalWebSocket,
    handshake_request: &RuntimeProxyRequest,
    shared: &RuntimeRotationProxyShared,
    websocket_session: &mut RuntimeWebsocketSessionState,
    message: WsMessage,
) -> Result<RuntimeWebsocketSessionReadAction> {
    match message {
        WsMessage::Text(text) => handle_runtime_proxy_websocket_text_message(
            session_id,
            local_socket,
            handshake_request,
            shared,
            websocket_session,
            text.as_ref(),
        ),
        WsMessage::Binary(_) => {
            runtime_proxy_log(
                shared,
                format!("websocket_session={session_id} inbound_binary_rejected"),
            );
            send_runtime_proxy_websocket_error(
                local_socket,
                400,
                "invalid_request_error",
                "Binary websocket messages are not supported by the runtime auto-rotate proxy.",
            )?;
            Ok(RuntimeWebsocketSessionReadAction::Continue)
        }
        WsMessage::Ping(payload) => {
            local_socket
                .send(WsMessage::Pong(payload))
                .context("failed to respond to runtime websocket ping")?;
            Ok(RuntimeWebsocketSessionReadAction::Continue)
        }
        WsMessage::Pong(_) | WsMessage::Frame(_) => Ok(RuntimeWebsocketSessionReadAction::Continue),
        WsMessage::Close(frame) => {
            runtime_proxy_log(
                shared,
                format!("websocket_session={session_id} local_close"),
            );
            websocket_session.close();
            let _ = local_socket.close(frame);
            Ok(RuntimeWebsocketSessionReadAction::Break)
        }
    }
}

fn handle_runtime_proxy_websocket_text_message(
    session_id: u64,
    local_socket: &mut RuntimeLocalWebSocket,
    handshake_request: &RuntimeProxyRequest,
    shared: &RuntimeRotationProxyShared,
    websocket_session: &mut RuntimeWebsocketSessionState,
    request_text: &str,
) -> Result<RuntimeWebsocketSessionReadAction> {
    let message_id = runtime_proxy_next_request_id(shared);
    let request_metadata = parse_runtime_websocket_request_metadata(request_text);
    runtime_proxy_log(
        shared,
        format!(
            "request={message_id} websocket_session={session_id} inbound_text previous_response_id={:?} turn_state={:?} bytes={}",
            request_metadata.previous_response_id,
            request_metadata
                .turn_state
                .clone()
                .or_else(|| runtime_request_turn_state(handshake_request)),
            request_text.len()
        ),
    );
    let compat_surface =
        runtime_detect_websocket_message_compatibility_surface(handshake_request, request_text);
    runtime_proxy_log_request_compatibility(shared, message_id, &compat_surface);
    proxy_runtime_websocket_text_message(RuntimeWebsocketTextMessageInput {
        session_id,
        request_id: message_id,
        local_socket,
        handshake_request,
        request_text,
        request_metadata: &request_metadata,
        shared,
        websocket_session,
    })?;
    if websocket_session.is_realtime_duplex() && websocket_session.has_socket() {
        let result = run_runtime_realtime_websocket_duplex_session(
            session_id,
            local_socket,
            handshake_request,
            shared,
            websocket_session,
        );
        websocket_session.reset();
        return Ok(RuntimeWebsocketSessionReadAction::Return(result));
    }
    Ok(RuntimeWebsocketSessionReadAction::Continue)
}

fn handle_runtime_proxy_websocket_read_error(
    session_id: u64,
    shared: &RuntimeRotationProxyShared,
    websocket_session: &mut RuntimeWebsocketSessionState,
    error: &WsError,
) -> Result<RuntimeWebsocketSessionReadAction> {
    if runtime_websocket_local_disconnect_error(error) {
        runtime_proxy_log(
            shared,
            format!("websocket_session={session_id} local_connection_closed"),
        );
        websocket_session.close();
        return Ok(RuntimeWebsocketSessionReadAction::Break);
    }
    runtime_proxy_log(
        shared,
        runtime_proxy_structured_log_message(
            "local_read_error",
            [
                runtime_proxy_log_field("websocket_session", session_id.to_string()),
                runtime_proxy_log_field(
                    "error",
                    runtime_websocket_error_log_value(&error.to_string()),
                ),
            ],
        ),
    );
    websocket_session.close();
    Err(anyhow::anyhow!(
        "runtime websocket session ended unexpectedly: {error}"
    ))
}
