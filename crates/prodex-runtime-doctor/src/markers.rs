pub const RUNTIME_DOCTOR_FACETS: &[&str] = &[
    "lane",
    "route",
    "profile",
    "reason",
    "transport",
    "provider",
    "family",
    "client",
    "tool_surface",
    "continuation",
    "origin",
    "warning",
    "quota_source",
    "quota_band",
    "five_hour_status",
    "weekly_status",
    "affinity",
    "context",
    "event",
    "stage",
    "state",
    "source",
    "request_shape",
    "exit",
    "mode",
    "tier",
    "decision",
    "reasons",
    "token_usage_source",
    "self_check",
    "budget_mode",
    "policy_reasons",
];

pub(crate) const RUNTIME_DOCTOR_WEBSOCKET_CONNECT_OVERFLOW_MARKERS: &[&str] = &[
    "websocket_connect_overflow_rejected",
    "websocket_connect_overflow_reject",
    "websocket_connect_overflow_enqueue",
    "websocket_connect_overflow_dispatch",
];

#[cfg(feature = "runtime-log-mojo")]
pub(crate) fn runtime_doctor_marker_is_known(value: &str) -> bool {
    matches!(
        value,
        "chain_retried_owner"
            | "chain_dead_upstream_confirmed"
            | "stale_continuation"
            | "runtime_proxy_queue_overloaded"
            | "runtime_proxy_active_limit_reached"
            | "runtime_proxy_lane_limit_reached"
            | "runtime_proxy_overload_backoff"
            | "runtime_proxy_admission_wait_started"
            | "runtime_proxy_admission_wait_exhausted"
            | "runtime_proxy_admission_recovered"
            | "runtime_proxy_queue_wait_started"
            | "runtime_proxy_queue_wait_exhausted"
            | "runtime_proxy_queue_recovered"
            | "profile_inflight_saturated"
            | "profile_inflight"
            | "upstream_connect_timeout"
            | "upstream_connect_dns_error"
            | "upstream_tls_handshake_error"
            | "upstream_connect_error"
            | "upstream_connect_http"
            | "upstream_close_before_completed"
            | "upstream_connection_closed"
            | "upstream_overload_passthrough"
            | "upstream_overloaded"
            | "upstream_read_error"
            | "upstream_send_error"
            | "upstream_stream_error"
            | "precommit_budget_exhausted"
            | "profile_retry_backoff"
            | "profile_transport_backoff"
            | "profile_transport_failure"
            | "profile_circuit_open"
            | "profile_circuit_half_open_probe"
            | "profile_health"
            | "profile_latency"
            | "profile_bad_pairing"
            | "profile_quota_quarantine"
            | "profile_auth_backoff"
            | "profile_auth_backoff_cleared"
            | "profile_auth_proactive_sync"
            | "profile_auth_proactive_sync_failed"
            | "previous_response_not_found"
            | "previous_response_negative_cache"
            | "previous_response_fresh_fallback"
            | "previous_response_fresh_fallback_blocked"
            | "previous_response_binding_cleared"
            | "previous_response_owner"
            | "previous_response_release_affinity"
            | "previous_response_release_deferred"
            | "previous_response_turn_state_rehydrated"
            | "compact_committed_owner"
            | "compact_followup_owner"
            | "compact_fresh_fallback_blocked"
            | "compact_pressure_shed"
            | "compact_lineage_released"
            | "compact_committed"
            | "compact_precommit_budget_exhausted"
            | "compact_candidate_exhausted"
            | "compact_retryable_failure"
            | "compact_transport_failure"
            | "compact_overload_conservative_retry"
            | "compact_quota_unclassified"
            | "compact_pre_send_allow_quota_exhausted"
            | "compact_final_failure"
            | "compact_exit_committed"
            | "compact_exit_committed_owner"
            | "compact_exit_followup_owner"
            | "compact_exit_fresh_fallback_blocked"
            | "compact_exit_pressure_shed"
            | "compact_exit_lineage_released"
            | "compact_exit_precommit_budget_exhausted"
            | "compact_exit_candidate_exhausted"
            | "compact_exit_retryable_failure"
            | "compact_exit_overload_conservative_retry"
            | "compact_exit_quota_unclassified"
            | "selection_keep_affinity"
            | "selection_keep_current"
            | "selection_plan"
            | "selection_pick"
            | "selection_skip_current"
            | "selection_skip_affinity"
            | "local_selection_blocked"
            | "responses_pre_send_skip"
            | "websocket_pre_send_skip"
            | "quota_release_profile_affinity"
            | "quota_release_affinity"
            | "quota_blocked"
            | "quota_critical_floor_before_send"
            | "upstream_usage_limit_passthrough"
            | "local_rewrite_upstream_start"
            | "local_rewrite_upstream_response"
            | "local_rewrite_request_detail"
            | "local_rewrite_web_search_options_fallback"
            | "local_rewrite_provider_model_fallback"
            | "local_rewrite_provider_auth_failure"
            | "local_rewrite_gemini_builtin_tool_fallback"
            | "local_rewrite_gemini_quota_rotate"
            | "local_rewrite_gemini_rate_limit_retry"
            | "local_rewrite_gemini_invalid_stream_retry"
            | "local_rewrite_gemini_invalid_stream_model_fallback"
            | "local_rewrite_gemini_quota_status_ready"
            | "local_rewrite_gemini_quota_status_unavailable"
            | "local_rewrite_gemini_compact_semantic"
            | "local_rewrite_gemini_compact_fallback"
            | "local_rewrite_gemini_synthetic_thought_signature"
            | "local_rewrite_gemini_live_sidecar_started"
            | "local_rewrite_gemini_live_sidecar_error"
            | "local_rewrite_gemini_live_sidecar_accept_error"
            | "local_rewrite_gemini_live_connected"
            | "local_rewrite_gemini_live_error"
            | "local_rewrite_gemini_live_sidecar_connected"
            | "local_rewrite_gemini_live_sidecar_session_error"
            | "local_rewrite_gemini_live_frame"
            | "local_rewrite_gemini_live_duplex_pump"
            | "compat_request_surface"
            | "compat_warning"
            | "smart_context_autopilot"
            | "runtime_proxy_sync_probe_pressure_pause"
            | "websocket_reuse_skip_quota_exhausted"
            | "websocket_reuse_watchdog"
            | "websocket_reuse_watchdog_timeout"
            | "websocket_reuse_locked_affinity_owner_fresh_retry"
            | "websocket_reuse_nonreplayable_fresh_retry"
            | "websocket_reuse_owner_fresh_retry"
            | "websocket_reuse_previous_response_blocked"
            | "websocket_reuse_stale_previous_response_blocked"
            | "websocket_precommit_frame_timeout"
            | "websocket_precommit_hold_timeout"
            | "websocket_dns_resolve_timeout"
            | "websocket_dns_overflow_enqueue"
            | "websocket_dns_overflow_dispatch"
            | "websocket_dns_overflow_reject"
            | "websocket_connect_local_pressure"
            | "websocket_connect_overflow_enqueue"
            | "websocket_connect_overflow_dispatch"
            | "websocket_connect_overflow_reject"
            | "websocket_connect_overflow_rejected"
            | "websocket_proxy_connect_start"
            | "websocket_proxy_tunnel_ok"
            | "websocket_proxy_tunnel_failure"
            | "profile_auth_recovered"
            | "profile_auth_recovery_failed"
            | "stream_read_error"
            | "token_usage"
            | "local_writer_error"
            | "first_upstream_chunk"
            | "first_local_chunk"
            | "state_save_ok"
            | "state_save_skipped"
            | "state_save_error"
            | "state_save_queued"
            | "state_save_queue_backpressure"
            | "continuation_journal_save_ok"
            | "continuation_journal_save_error"
            | "continuation_journal_save_queued"
            | "continuation_journal_queue_backpressure"
            | "runtime_proxy_restore_counts"
            | "runtime_proxy_startup_audit"
            | "runtime_proxy_upstream_proxy_mode"
            | "profile_probe_refresh_queued"
            | "profile_probe_refresh_start"
            | "profile_probe_refresh_ok"
            | "profile_probe_refresh_error"
            | "profile_probe_refresh_backpressure"
            | "profile_probe_refresh_panic"
            | "selection_skip_sync_probe"
            | "quota_blocked_affinity_released"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelectionBucket {
    Picked,
    Kept,
    Skipped,
    Blocked,
}

pub(crate) fn selection_bucket(marker: &str) -> Option<SelectionBucket> {
    match marker {
        "selection_pick" => Some(SelectionBucket::Picked),
        "selection_keep_affinity" | "selection_keep_current" => Some(SelectionBucket::Kept),
        "selection_skip_current" | "selection_skip_affinity" | "selection_skip_sync_probe" => {
            Some(SelectionBucket::Skipped)
        }
        "local_selection_blocked"
        | "responses_pre_send_skip"
        | "websocket_pre_send_skip"
        | "quota_critical_floor_before_send"
        | "precommit_budget_exhausted"
        | "compact_precommit_budget_exhausted"
        | "compact_candidate_exhausted" => Some(SelectionBucket::Blocked),
        _ => None,
    }
}
