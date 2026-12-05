use crate::{
    RuntimeProxyRequest, is_runtime_chat_completions_path, is_runtime_compact_path,
    is_runtime_responses_path, runtime_proxy_request_header_value, runtime_proxy_request_origin,
    runtime_request_explicit_session_id, runtime_request_session_id_from_turn_metadata,
    runtime_request_turn_state,
};

// Match the bounded policy limit while preserving flags from every tool label.
const COMPATIBILITY_SURFACE_MAX_TOOL_LABELS_PER_CALL: usize = 1_024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeRequestCompatibilitySurface {
    pub stage: &'static str,
    pub family: &'static str,
    pub client: &'static str,
    pub route: &'static str,
    pub transport: &'static str,
    pub stream: &'static str,
    pub tool_surface: String,
    pub continuation: String,
    pub request_origin: &'static str,
    pub approval: bool,
    pub user_agent: String,
    pub warnings: Vec<&'static str>,
}

pub fn runtime_detect_request_compatibility_surface(
    request: &RuntimeProxyRequest,
    stage: &'static str,
    transport: &'static str,
) -> RuntimeRequestCompatibilitySurface {
    runtime_detect_request_compatibility_surface_with_body(request, &request.body, stage, transport)
}

fn runtime_detect_request_compatibility_surface_with_body(
    request: &RuntimeProxyRequest,
    body: &[u8],
    stage: &'static str,
    transport: &'static str,
) -> RuntimeRequestCompatibilitySurface {
    let route = route_label(request);
    let value = serde_json::from_slice::<serde_json::Value>(body).ok();
    let request_plan = crate::request_shape::runtime_request_body_plan(body);
    let previous_response_id = request_plan
        .as_ref()
        .is_some_and(|plan| plan.previous_response_id.is_some());
    let session_id = runtime_request_explicit_session_id(request).is_some()
        || runtime_request_session_id_from_turn_metadata(request).is_some()
        || request_plan
            .as_ref()
            .is_some_and(|plan| plan.session_id.is_some());
    let tools = value
        .as_ref()
        .and_then(|value| value.get("tools"))
        .and_then(serde_json::Value::as_array);
    let tool_labels = tools
        .into_iter()
        .flatten()
        .filter_map(|tool| {
            tool.get("type")
                .or_else(|| tool.get("name"))
                .and_then(serde_json::Value::as_str)
        })
        .collect::<Vec<_>>();
    let user_agent = runtime_proxy_request_header_value(&request.headers, "user-agent");
    let subagent_header =
        runtime_proxy_request_header_value(&request.headers, "x-openai-subagent").is_some();
    let codex_headers = runtime_proxy_request_header_value(&request.headers, "x-codex-turn-state")
        .is_some()
        || subagent_header
        || runtime_proxy_request_header_value(&request.headers, "session-id").is_some();
    let explicit_stream = value
        .as_ref()
        .and_then(|value| value.get("stream"))
        .and_then(serde_json::Value::as_bool);
    let mut facts = [
        match route {
            "responses" => 0,
            "compact" => 1,
            "chat_completions" => 2,
            _ => 3,
        },
        i64::from(transport == "websocket"),
        i64::from(codex_headers),
        i64::from(subagent_header),
        i64::from(runtime_proxy_request_origin(&request.headers).is_some()),
        explicit_stream.map_or(-1, i64::from),
        i64::from(previous_response_id),
        i64::from(runtime_request_turn_state(request).is_some()),
        i64::from(session_id),
        i64::from(tools.is_some_and(|tools| !tools.is_empty())),
    ];
    let first_chunk_length = tool_labels
        .len()
        .min(COMPATIBILITY_SURFACE_MAX_TOOL_LABELS_PER_CALL);
    let mut plan = prodex_kernel::runtime::compatibility_surface_plan(
        facts,
        user_agent.unwrap_or_default(),
        &tool_labels[..first_chunk_length],
    )
    .expect("kernel compatibility-surface planning returned an invalid result");
    facts[9] = 0;
    for labels in
        tool_labels[first_chunk_length..].chunks(COMPATIBILITY_SURFACE_MAX_TOOL_LABELS_PER_CALL)
    {
        let extra_plan = prodex_kernel::runtime::compatibility_surface_plan(
            facts,
            user_agent.unwrap_or_default(),
            labels,
        )
        .expect("kernel compatibility-surface planning returned an invalid result");
        plan[3] |= extra_plan[3];
    }

    RuntimeRequestCompatibilitySurface {
        stage,
        family: compatibility_tag_label(&["unknown", "codex", "openai_compatible"], plan[0]),
        client: compatibility_tag_label(
            &[
                "unknown",
                "codex_subagent",
                "codex_cli",
                "chat_completions_client",
                "responses_client",
            ],
            plan[1],
        ),
        route,
        transport,
        stream: compatibility_tag_label(&["unary", "streaming"], plan[2]),
        tool_surface: prodex_kernel::runtime::compatibility_tool_surface(plan[3])
            .expect("kernel compatibility tool surface returned invalid output"),
        continuation: prodex_kernel::runtime::compatibility_continuation_surface(plan[4])
            .expect("kernel compatibility continuation surface returned invalid output"),
        request_origin: compatibility_tag_label(&["external", "internal"], plan[6]),
        approval: plan[3] & 32 != 0,
        user_agent: prodex_kernel::runtime::compatibility_user_agent_display(user_agent)
            .expect("kernel compatibility user-agent display returned invalid output"),
        warnings: compatibility_flag_labels(
            plan[5],
            &[
                (1, "unknown_client_family"),
                (2, "websocket_previous_response_without_turn_state"),
            ],
        ),
    }
}

fn compatibility_tag_label(labels: &'static [&'static str], tag: i64) -> &'static str {
    usize::try_from(tag)
        .ok()
        .and_then(|index| labels.get(index))
        .copied()
        .unwrap_or(labels[0])
}

fn compatibility_flag_labels(
    flags: i64,
    labels: &'static [(i64, &'static str)],
) -> Vec<&'static str> {
    labels
        .iter()
        .filter_map(|(flag, label)| (flags & flag != 0).then_some(*label))
        .collect()
}

fn route_label(request: &RuntimeProxyRequest) -> &'static str {
    if is_runtime_compact_path(&request.path_and_query) {
        "compact"
    } else if is_runtime_responses_path(&request.path_and_query) {
        "responses"
    } else if is_runtime_chat_completions_path(&request.path_and_query) {
        "chat_completions"
    } else {
        "standard"
    }
}

pub fn runtime_detect_websocket_message_compatibility_surface(
    handshake_request: &RuntimeProxyRequest,
    request_text: &str,
) -> RuntimeRequestCompatibilitySurface {
    runtime_detect_request_compatibility_surface_with_body(
        handshake_request,
        request_text.as_bytes(),
        "message",
        "websocket",
    )
}

pub fn runtime_capability_log_safe_value(value: &str) -> String {
    prodex_kernel::runtime::compatibility_log_safe_value(value)
        .expect("the shared policy capability-log sanitization returned invalid output")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compatibility_diagnostics_use_compiled_kernel_sanitization() {
        for (text, expected) in [
            ("", "-"),
            ("openai-cli/0.15.3", "openai-cli/0.15.3"),
            ("Codex Client", "Codex_Client"),
            ("test\r\nnext", "test__next"),
            ("日本語🧭", "____"),
            ("e\u{301}", "e_"),
            (" x\u{2003}y ", "_x_y_"),
        ] {
            assert_eq!(
                runtime_capability_log_safe_value(text),
                expected,
                "{text:?}"
            );
        }

        let surface = runtime_detect_request_compatibility_surface(
            &RuntimeProxyRequest {
                method: "POST".to_string(),
                path_and_query: "/backend-api/codex/responses".to_string(),
                headers: vec![
                    ("user-agent".to_string(), "\u{2003}Codex CLI\u{3000}".to_string()),
                    ("x-codex-turn-state".to_string(), "turn-123".to_string()),
                    ("session-id".to_string(), "session-123".to_string()),
                ],
                body: br#"{"previous_response_id":"resp-1","tools":[{"type":"web_search"},{"type":"shell_tool"},{"type":"approval_tool"}]}"#.to_vec(),
            },
            "request",
            "websocket",
        );
        assert_eq!(surface.tool_surface, "approval+shell+tools+web");
        assert_eq!(surface.continuation, "previous_response+session+turn_state");
        assert_eq!(surface.user_agent, "Codex CLI");
    }

    #[test]
    fn compact_request_is_unary_and_tracks_session() {
        let request = RuntimeProxyRequest {
            method: "POST".to_string(),
            path_and_query: "/backend-api/codex/responses/compact".to_string(),
            headers: vec![("session-id".to_string(), "session-123".to_string())],
            body: br#"{"input":[]}"#.to_vec(),
        };
        let surface = runtime_detect_request_compatibility_surface(&request, "request", "http");
        assert_eq!(surface.route, "compact");
        assert_eq!(surface.stream, "unary");
        assert!(surface.continuation.contains("session"));
    }

    #[test]
    fn responses_tools_are_classified_without_provider_specific_logic() {
        let request = RuntimeProxyRequest {
            method: "POST".to_string(),
            path_and_query: "/backend-api/codex/responses".to_string(),
            headers: vec![("user-agent".to_string(), "codex-cli".to_string())],
            body: br#"{"tools":[{"type":"web_search"}]}"#.to_vec(),
        };
        let surface = runtime_detect_request_compatibility_surface(&request, "request", "http");
        assert_eq!(surface.family, "codex");
        assert!(surface.tool_surface.contains("web"));
    }

    #[test]
    fn compatibility_surface_matches_expected_values() {
        let oversized_tools = (0..1_025)
            .map(|index| {
                serde_json::json!({
                    "type": if index == 1_024 { "shell_tool" } else { "function" }
                })
            })
            .collect::<Vec<_>>();
        let fixtures = [
            (
                RuntimeProxyRequest {
                    method: "POST".to_string(),
                    path_and_query: "/backend-api/codex/responses".to_string(),
                    headers: vec![
                        ("User-Agent".to_string(), "  Codex CLI/0.1  ".to_string()),
                        ("x-openai-subagent".to_string(), "1".to_string()),
                        (
                            "x-prodex-internal-request-origin".to_string(),
                            "runtime".to_string(),
                        ),
                        ("x-codex-turn-state".to_string(), "turn-1".to_string()),
                        (
                            "x-codex-turn-metadata".to_string(),
                            r#"{"session_id":"session-turn"}"#.to_string(),
                        ),
                    ],
                    body: br#"{"previous_response_id":"resp_1","stream":false,"tools":[{"type":"web_search"},{"type":"mcp_call"},{"name":"approval_tool"},{"type":"shell_tool"}]}"#.to_vec(),
                },
                "handshake",
                "http",
                RuntimeRequestCompatibilitySurface {
                    stage: "handshake",
                    family: "codex",
                    client: "codex_subagent",
                    route: "responses",
                    transport: "http",
                    stream: "unary",
                    tool_surface: "approval+mcp+shell+tools+web".to_string(),
                    continuation: "previous_response+session+turn_state".to_string(),
                    request_origin: "internal",
                    approval: true,
                    user_agent: "Codex CLI/0.1".to_string(),
                    warnings: vec![],
                },
            ),
            (
                RuntimeProxyRequest {
                    method: "POST".to_string(),
                    path_and_query: "/backend-api/codex/responses/compact".to_string(),
                    headers: vec![("session_id".to_string(), " session-42 ".to_string())],
                    body: br#"{"previous_response_id":"resp_2","stream":true,"tools":[]}"#.to_vec(),
                },
                "request",
                "websocket",
                RuntimeRequestCompatibilitySurface {
                    stage: "request",
                    family: "codex",
                    client: "codex_cli",
                    route: "compact",
                    transport: "websocket",
                    stream: "unary",
                    tool_surface: "none".to_string(),
                    continuation: "previous_response+session".to_string(),
                    request_origin: "external",
                    approval: false,
                    user_agent: "-".to_string(),
                    warnings: vec!["websocket_previous_response_without_turn_state"],
                },
            ),
            (
                RuntimeProxyRequest {
                    method: "POST".to_string(),
                    path_and_query: "/unknown".to_string(),
                    headers: vec![("user-agent".to_string(), "  ".to_string())],
                    body: b"{not-json".to_vec(),
                },
                "message",
                "http",
                RuntimeRequestCompatibilitySurface {
                    stage: "message",
                    family: "unknown",
                    client: "unknown",
                    route: "standard",
                    transport: "http",
                    stream: "unary",
                    tool_surface: "none".to_string(),
                    continuation: "none".to_string(),
                    request_origin: "external",
                    approval: false,
                    user_agent: "-".to_string(),
                    warnings: vec!["unknown_client_family"],
                },
            ),
            (
                RuntimeProxyRequest {
                    method: "POST".to_string(),
                    path_and_query: "/v1/chat/completions".to_string(),
                    headers: vec![],
                    body: br#"{"stream":"true","previous_response_id":7,"session_id":{"id":"x"},"tools":[{"type":4,"name":"web_computer_shell"},null]}"#.to_vec(),
                },
                "message",
                "http",
                RuntimeRequestCompatibilitySurface {
                    stage: "message",
                    family: "openai_compatible",
                    client: "chat_completions_client",
                    route: "chat_completions",
                    transport: "http",
                    stream: "unary",
                    tool_surface: "tools".to_string(),
                    continuation: "none".to_string(),
                    request_origin: "external",
                    approval: false,
                    user_agent: "-".to_string(),
                    warnings: vec![],
                },
            ),
            (
                RuntimeProxyRequest {
                    method: "POST".to_string(),
                    path_and_query: "/backend-api/codex/responses".to_string(),
                    headers: vec![],
                    body: serde_json::json!({"tools": oversized_tools})
                        .to_string()
                        .into_bytes(),
                },
                "request",
                "http",
                RuntimeRequestCompatibilitySurface {
                    stage: "request",
                    family: "openai_compatible",
                    client: "responses_client",
                    route: "responses",
                    transport: "http",
                    stream: "streaming",
                    tool_surface: "shell+tools".to_string(),
                    continuation: "none".to_string(),
                    request_origin: "external",
                    approval: false,
                    user_agent: "-".to_string(),
                    warnings: vec![],
                },
            ),
        ];
        for (request, stage, transport, expected) in fixtures {
            assert_eq!(
                runtime_detect_request_compatibility_surface(&request, stage, transport),
                expected,
                "path={} stage={stage} transport={transport}",
                request.path_and_query
            );
        }

        let handshake_request = RuntimeProxyRequest {
            method: "GET".to_string(),
            path_and_query: "/backend-api/codex/responses".to_string(),
            headers: vec![("user-agent".to_string(), "Codex CLI/0.1".to_string())],
            body: vec![],
        };
        assert_eq!(
            runtime_detect_websocket_message_compatibility_surface(
                &handshake_request,
                r#"{"previous_response_id":"resp_3","session_id":"session-3","stream":true}"#,
            ),
            RuntimeRequestCompatibilitySurface {
                stage: "message",
                family: "codex",
                client: "codex_cli",
                route: "responses",
                transport: "websocket",
                stream: "streaming",
                tool_surface: "none".to_string(),
                continuation: "previous_response+session".to_string(),
                request_origin: "external",
                approval: false,
                user_agent: "Codex CLI/0.1".to_string(),
                warnings: vec!["websocket_previous_response_without_turn_state"],
            }
        );
    }
}
