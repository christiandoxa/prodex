use super::*;
use serde_json::Value;

fn replay_request(record: &Value) -> RuntimeProxyRequest {
    let headers = record["headers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|header| {
            (
                header["name"].as_str().unwrap().to_string(),
                header["value"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    RuntimeProxyRequest {
        method: record["method"].as_str().unwrap().to_string(),
        path_and_query: record["path_and_query"].as_str().unwrap().to_string(),
        headers,
        body: if record["body"].is_null() {
            Vec::new()
        } else {
            record["body"].to_string().into_bytes()
        },
    }
}

#[test]
fn codex_sse_replay_classifies_the_request_and_observes_stream_affinity() {
    let capture: Value = serde_json::from_str(include_str!(
        "../../../../scripts/compat/replay-fixtures/codex_sse_capture_replay.json"
    ))
    .unwrap();
    let request = replay_request(&capture["records"][0]);
    let surface = runtime_detect_request_compatibility_surface(&request, "request", "http");
    assert_eq!(surface.family, "codex");
    assert_eq!(surface.client, "codex_subagent");
    assert_eq!(surface.route, "responses");
    assert_eq!(surface.stream, "streaming");
    assert_eq!(surface.continuation, "previous_response+session+turn_state");
    assert!(surface.warnings.is_empty());

    let stream = capture["records"][1]["stream"].as_str().unwrap().as_bytes();
    assert_eq!(
        inspect_runtime_sse_buffer(stream),
        RuntimeSseInspectionProgress::Commit {
            response_ids: vec!["<id>".to_string(), "<response_id>".to_string()],
            turn_state: Some("<turn_state>".to_string()),
        }
    );
    let mut events = RuntimeSseEventStream::default();
    let mut kinds = Vec::new();
    let mut observe = |event: RuntimeParsedSseEvent| kinds.extend(event.event_type);
    for chunk in stream.chunks(7) {
        events.consume_chunk(chunk, &mut observe);
    }
    events.finish_pending(observe);
    assert_eq!(
        kinds,
        [
            "response.created",
            "response.metadata",
            "response.output_item.added",
            "response.completed"
        ]
    );
}

#[test]
fn codex_websocket_replay_combines_handshake_and_message_metadata() {
    let capture: Value = serde_json::from_str(include_str!(
        "../../../../scripts/compat/replay-fixtures/codex_websocket_capture_replay.json"
    ))
    .unwrap();
    let handshake = replay_request(&capture["records"][0]);
    let message = capture["records"][1]["message"].to_string();
    let surface = runtime_detect_websocket_message_compatibility_surface(&handshake, &message);
    assert_eq!(surface.client, "codex_cli");
    assert_eq!(surface.route, "responses");
    assert_eq!(surface.transport, "websocket");
    assert_eq!(surface.stream, "streaming");
    assert_eq!(surface.continuation, "previous_response+session+turn_state");
    assert!(surface.warnings.is_empty());
    assert_eq!(
        parse_runtime_websocket_request_metadata(&message),
        RuntimeWebsocketRequestMetadata {
            previous_response_id: Some("<previous_response_id>".to_string()),
            session_id: Some("<session_id>".to_string()),
            previous_response_fresh_fallback_shape: Some(
                RuntimePreviousResponseFreshFallbackShape::ContextDependentContinuation,
            ),
            ..RuntimeWebsocketRequestMetadata::default()
        }
    );
}
