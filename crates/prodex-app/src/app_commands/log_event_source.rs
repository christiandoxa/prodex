use std::collections::BTreeMap;

pub(super) struct OperationalEventPlan {
    pub(super) source: &'static str,
    pub(super) load_fields: Option<BTreeMap<String, String>>,
}

pub(super) fn operational_event_plan(
    event: &str,
    fields: &BTreeMap<String, String>,
) -> anyhow::Result<Option<OperationalEventPlan>> {
    const MAX_EVENT_BYTES: usize = 65_536;
    const MAX_FIELDS: usize = 1_048_576;
    const MAX_FIELD_BYTES: usize = 67_108_864;

    if event.is_empty() || event.len() > MAX_EVENT_BYTES || fields.len() > MAX_FIELDS {
        anyhow::bail!("operational log event exceeds supported input bounds");
    }
    if fields
        .iter()
        .try_fold(MAX_FIELD_BYTES, |remaining, (key, value)| {
            remaining.checked_sub(key.len())?.checked_sub(value.len())
        })
        .is_none()
    {
        anyhow::bail!("operational log fields exceed supported input bounds");
    }
    if matches!(
        event,
        "stream_payload" | "upstream_payload" | "token_usage" | "token_usage_progress"
    ) {
        return Ok(None);
    }

    let field = |key| fields.get(key).map(String::as_str);
    let tool_surface = field("tool_surface");
    let continuation = field("continuation");
    let family = field("family");
    let decision = field("decision");
    if [tool_surface, continuation, family, decision]
        .into_iter()
        .flatten()
        .any(|value| value.len() > MAX_EVENT_BYTES)
    {
        anyhow::bail!("operational log classification field is too long");
    }

    let mut source = match event {
        "request_captured" => "request",
        "compat_request_surface" => {
            let tools = tool_surface.unwrap_or_default();
            if tools.contains("mcp") {
                "mcp"
            } else if tools.contains("sub_agent") || tools.contains("subagent") {
                "agent"
            } else if tool_surface.is_some_and(|value| value != "none")
                || continuation.is_some_and(|value| value != "none")
                || family.is_some_and(|value| value != "codex")
            {
                "request"
            } else {
                return Ok(None);
            }
        }
        "profile_commit" if field("switched") != Some("true") => return Ok(None),
        "smart_context_prepare_fallback" => match decision {
            Some("pass_through") => return Ok(None),
            Some(_) => "smart",
            None => "event",
        },
        "route_decision"
        | "selection_plan"
        | "selection_pick"
        | "selection_keep_affinity"
        | "selection_keep_current"
        | "selection_skip_current"
        | "selection_skip_affinity"
        | "selection_skip_sync_probe"
        | "local_selection_blocked"
        | "route_affinity_recompute"
        | "route_affinity_recompute_result"
        | "profile_commit"
        | "previous_response_owner"
        | "previous_response_not_found"
        | "previous_response_negative_cache"
        | "previous_response_fresh_fallback"
        | "previous_response_fresh_fallback_blocked"
        | "previous_response_turn_state_rehydrated"
        | "session_rotation_release_affinity"
        | "binding_prompt_cache"
        | "upgrade"
        | "upgraded" => "route",
        "profile_quota_exhausted"
        | "quota_exhausted"
        | "quota_blocked"
        | "quota_critical_floor_before_send"
        | "profile_quota_quarantine"
        | "profile_probe_refresh_start"
        | "profile_probe_refresh_ok"
        | "compact_pre_send_allow_quota_exhausted"
        | "upstream_usage_limit_passthrough"
        | "upstream_overload_passthrough" => "quota",
        "profile_retry_backoff"
        | "compact_retryable_failure"
        | "compact_overload_conservative_retry"
        | "local_rewrite_gemini_quota_rotate"
        | "local_rewrite_gemini_rate_limit_retry"
        | "local_rewrite_gemini_invalid_stream_retry"
        | "websocket_reuse_owner_fresh_retry"
        | "websocket_reuse_nonreplayable_fresh_retry"
        | "websocket_reuse_locked_affinity_owner_fresh_retry" => "retry",
        "profile_transport_backoff"
        | "rotation_waiting_for_recovery"
        | "profile_circuit_open"
        | "profile_circuit_half_open_probe"
        | "websocket_reuse_watchdog_timeout"
        | "profile_auth_backoff" => "backoff",
        "profile_transport_failure" | "profile_health" | "profile_bad_pairing" => "health",
        "profile_auth_recovery_failed" | "profile_auth_background_refresh_failed" => "error",
        "profile_auth_recovered" => "model",
        "upstream_start"
        | "upstream_response"
        | "upstream_async_start"
        | "upstream_async_response"
        | "upstream_connect_start"
        | "upstream_connect_ok"
        | "upstream_connect_error" => "upstream",
        "first_upstream_chunk" | "first_local_chunk" | "stream_complete" | "committed" => "stream",
        "buffered_response_complete" => "response",
        "terminal_event" => "terminal",
        "local_rewrite_gemini_builtin_tool_fallback" => "tool",
        "runtime_proxy_queue_overloaded"
        | "runtime_proxy_active_limit_reached"
        | "runtime_proxy_lane_limit_reached"
        | "runtime_proxy_overload_backoff"
        | "runtime_proxy_admission_wait_exhausted"
        | "runtime_proxy_queue_wait_exhausted"
        | "profile_inflight_saturated"
        | "websocket_dns_overflow_reject"
        | "websocket_connect_overflow_reject"
        | "websocket_connect_overflow_rejected" => "load",
        "smart_context_autopilot" | "smart_context_prepare_error" | "smart_context_disabled" => {
            "smart"
        }
        "local_rewrite_request_detail"
        | "local_rewrite_provider_model_fallback"
        | "local_rewrite_provider_auth_failure" => "model",
        "websocket_precommit_frame_timeout"
        | "websocket_precommit_hold_timeout"
        | "websocket_dns_resolve_timeout"
        | "websocket_proxy_tunnel_failure"
        | "upstream_connect_timeout"
        | "upstream_connect_dns_error"
        | "upstream_tls_handshake_error"
        | "runtime_log_gap"
        | "runtime_proxy_async_log_dropped"
        | "upstream_read_error"
        | "upstream_send_error"
        | "upstream_stream_error"
        | "upstream_close_before_completed"
        | "upstream_connection_closed"
        | "stream_read_error"
        | "local_writer_error"
        | "invalid_previous_response_id"
        | "session_error"
        | "local_connection_closed"
        | "profile_probe_refresh_error"
        | "smart_context_token_calibration_save_error" => "error",
        _ if event.contains("compact") => "compact",
        _ if event.starts_with("super_expose_exec_") => "tool",
        _ if event.contains("mcp")
            || event.starts_with("expose_")
            || event.starts_with("super_expose_") =>
        {
            "mcp"
        }
        _ if event.contains("sub_agent") || event.contains("subagent") => "agent",
        _ if event.starts_with("local_rewrite_") && event.contains("retry") => "retry",
        _ if event.starts_with("local_rewrite_") && event.contains("error") => "error",
        _ => "event",
    };
    if source == "load" && !super::is_routine_load_event(event) {
        source = "error";
    }
    let load_fields = (source == "load").then(|| {
        fields
            .iter()
            .filter_map(|(key, value)| match key.as_str() {
                "path" => Some((key.clone(), super::safe_endpoint(value))),
                "profile" | "route" | "lane" | "transport" | "context" | "provider" | "model"
                | "limit" | "hard_limit" | "reason" => Some((key.clone(), value.clone())),
                _ => None,
            })
            .collect()
    });
    Ok(Some(OperationalEventPlan {
        source,
        load_fields,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(values: &[(&str, &str)]) -> BTreeMap<String, String> {
        values
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    #[test]
    fn operational_event_plan_keeps_source_and_visibility_precedence() {
        let request = operational_event_plan("request_captured", &BTreeMap::new())
            .unwrap()
            .unwrap();
        assert_eq!(request.source, "request");
        assert_eq!(request.load_fields, None);

        let mcp = operational_event_plan(
            "compat_request_surface",
            &fields(&[("tool_surface", "mcp,functions")]),
        )
        .unwrap()
        .unwrap();
        assert_eq!(mcp.source, "mcp");
        assert_eq!(mcp.load_fields, None);

        let quiet = operational_event_plan(
            "compat_request_surface",
            &fields(&[
                ("tool_surface", "none"),
                ("continuation", "none"),
                ("family", "codex"),
            ]),
        )
        .unwrap();
        assert!(quiet.is_none());

        let fallback = operational_event_plan(
            "smart_context_prepare_fallback",
            &fields(&[("decision", "pass_through")]),
        )
        .unwrap();
        assert!(fallback.is_none());
    }

    #[test]
    fn load_events_keep_only_safe_display_fields() {
        let fields = fields(&[
            ("path", "https://example.com/responses?ignored=true"),
            ("profile", "synthetic"),
            ("authorization", "placeholder"),
        ]);
        let routine = operational_event_plan("runtime_proxy_active_limit_reached", &fields)
            .unwrap()
            .unwrap();
        assert_eq!(routine.source, "load");
        assert_eq!(
            routine.load_fields.unwrap(),
            BTreeMap::from([
                ("path".into(), "/responses".into()),
                ("profile".into(), "synthetic".into()),
            ])
        );
        let overload = operational_event_plan("runtime_proxy_queue_overloaded", &fields)
            .unwrap()
            .unwrap();
        assert_eq!(overload.source, "error");
        assert!(overload.load_fields.is_none());
    }
}
