use super::compact::runtime_doctor_has_compact_exit;
use super::runtime_doctor_top_facet;
use crate::RuntimeDoctorSummary;
use crate::diagnosis::runtime_doctor_marker_count;

#[derive(Clone, Copy)]
pub(super) enum DiagnosisKind {
    NoPointer,
    NoLog,
    EmptyLog,
    ProxyOverloadBackoff,
    LanePressure,
    ActivePressure,
    QueueOverload,
    CircuitOpen,
    CircuitHalfOpen,
    WebsocketFrameTimeout,
    WebsocketHoldTimeout,
    WebsocketDnsTimeout,
    WebsocketDnsReject,
    WebsocketDnsOverflow,
    WebsocketLocalPressure,
    WebsocketConnectReject,
    WebsocketConnectEnqueue,
    WebsocketConnectDispatch,
    WebsocketTunnelFailure,
    ProfileInflight,
    ProfileHealth,
    ProfileBadPairing,
    ProfileAuthFailure,
    ProviderAuthFailure,
    CompactFallbackBlocked,
    CompactPressureShed,
    ChainDead,
    StaleContinuation,
    ChainRetried,
    PreviousResponseBlocked,
    PreviousResponseFallback,
    PreviousResponseNotFound,
    CompactFinalFailure,
    CompactExitPaths,
    CompatWarning,
    DeadContinuations,
    SuspectContinuations,
    WebsocketWatchdog,
    AuthRecovered,
    PrecommitBudget,
    QuotaHardening,
    GeminiQuotaRetry,
    ProviderModelFallback,
    GeminiStreamRetry,
    GeminiCompactFallback,
    GeminiLiveError,
    StreamRead,
    LocalWriter,
    UpstreamConnect,
    StateSave,
    Persistence,
    SyncProbe,
    ProbeBackpressure,
    DegradedRoutes,
    OrphanDirs,
    ProbeError,
    ProbeActivity,
    WriterStall,
    BrokerMismatch,
    BinaryMismatch,
    Selection,
    NoRecentFailure,
}

use DiagnosisKind::*;

const SELECTION_MARKERS: &[&str] = &[
    "selection_keep_affinity",
    "selection_keep_current",
    "selection_pick",
    "selection_skip_current",
    "selection_skip_affinity",
    "selection_skip_sync_probe",
    "local_selection_blocked",
    "precommit_budget_exhausted",
    "compact_precommit_budget_exhausted",
    "compact_candidate_exhausted",
    "compact_transport_failure",
    "local_rewrite_gemini_quota_rotate",
];

const TRANSPORT_MARKERS: &[&str] = &[
    "stream_read_error",
    "upstream_connect_timeout",
    "upstream_connect_dns_error",
    "upstream_tls_handshake_error",
    "upstream_connect_error",
    "upstream_connect_http",
    "upstream_close_before_completed",
    "upstream_connection_closed",
    "upstream_read_error",
    "upstream_send_error",
    "upstream_stream_error",
    "compact_transport_failure",
    "profile_transport_failure",
    "profile_transport_backoff",
    "profile_circuit_open",
    "profile_circuit_half_open_probe",
    "websocket_precommit_frame_timeout",
    "websocket_precommit_hold_timeout",
    "websocket_dns_resolve_timeout",
    "websocket_dns_overflow_enqueue",
    "websocket_dns_overflow_dispatch",
    "websocket_dns_overflow_reject",
    "websocket_connect_local_pressure",
    "websocket_connect_overflow_enqueue",
    "websocket_connect_overflow_dispatch",
    "websocket_connect_overflow_reject",
    "websocket_connect_overflow_rejected",
    "websocket_proxy_tunnel_failure",
    "local_writer_error",
    "local_rewrite_gemini_invalid_stream_retry",
    "local_rewrite_gemini_invalid_stream_model_fallback",
    "local_rewrite_gemini_live_error",
    "local_rewrite_gemini_live_sidecar_error",
    "local_rewrite_gemini_live_sidecar_session_error",
    "local_rewrite_gemini_live_sidecar_accept_error",
];

// The first matching group wins when the sampled log contains multiple symptoms.
const EARLY_DIAGNOSES: &[(DiagnosisKind, &[&str])] = &[
    (ProxyOverloadBackoff, &["runtime_proxy_overload_backoff"]),
    (LanePressure, &["runtime_proxy_lane_limit_reached"]),
    (ActivePressure, &["runtime_proxy_active_limit_reached"]),
    (QueueOverload, &["runtime_proxy_queue_overloaded"]),
    (CircuitOpen, &["profile_circuit_open"]),
    (CircuitHalfOpen, &["profile_circuit_half_open_probe"]),
    (
        WebsocketFrameTimeout,
        &["websocket_precommit_frame_timeout"],
    ),
    (WebsocketHoldTimeout, &["websocket_precommit_hold_timeout"]),
    (WebsocketDnsTimeout, &["websocket_dns_resolve_timeout"]),
    (WebsocketDnsReject, &["websocket_dns_overflow_reject"]),
    (
        WebsocketDnsOverflow,
        &[
            "websocket_dns_overflow_enqueue",
            "websocket_dns_overflow_dispatch",
        ],
    ),
    (
        WebsocketLocalPressure,
        &["websocket_connect_local_pressure"],
    ),
    (
        WebsocketConnectReject,
        &[
            "websocket_connect_overflow_rejected",
            "websocket_connect_overflow_reject",
        ],
    ),
    (
        WebsocketConnectEnqueue,
        &["websocket_connect_overflow_enqueue"],
    ),
    (
        WebsocketConnectDispatch,
        &["websocket_connect_overflow_dispatch"],
    ),
    (WebsocketTunnelFailure, &["websocket_proxy_tunnel_failure"]),
    (ProfileInflight, &["profile_inflight_saturated"]),
    (ProfileHealth, &["profile_health"]),
    (ProfileBadPairing, &["profile_bad_pairing"]),
    (ProfileAuthFailure, &["profile_auth_recovery_failed"]),
    (
        ProviderAuthFailure,
        &["local_rewrite_provider_auth_failure"],
    ),
    (CompactFallbackBlocked, &["compact_fresh_fallback_blocked"]),
    (CompactPressureShed, &["compact_pressure_shed"]),
    (ChainDead, &["chain_dead_upstream_confirmed"]),
    (StaleContinuation, &["stale_continuation"]),
    (ChainRetried, &["chain_retried_owner"]),
    (
        PreviousResponseBlocked,
        &["previous_response_fresh_fallback_blocked"],
    ),
    (
        PreviousResponseFallback,
        &["previous_response_fresh_fallback"],
    ),
    (PreviousResponseNotFound, &["previous_response_not_found"]),
    (CompactFinalFailure, &["compact_final_failure"]),
];

const LATER_DIAGNOSES: &[(DiagnosisKind, &[&str])] = &[
    (WebsocketWatchdog, &["websocket_reuse_watchdog"]),
    (AuthRecovered, &["profile_auth_recovered"]),
    (PrecommitBudget, &["precommit_budget_exhausted"]),
    (
        QuotaHardening,
        &[
            "upstream_usage_limit_passthrough",
            "responses_pre_send_skip",
            "websocket_pre_send_skip",
            "quota_critical_floor_before_send",
        ],
    ),
    (
        GeminiQuotaRetry,
        &[
            "local_rewrite_gemini_quota_rotate",
            "local_rewrite_gemini_rate_limit_retry",
        ],
    ),
    (
        ProviderModelFallback,
        &["local_rewrite_provider_model_fallback"],
    ),
    (
        GeminiStreamRetry,
        &[
            "local_rewrite_gemini_invalid_stream_retry",
            "local_rewrite_gemini_invalid_stream_model_fallback",
        ],
    ),
    (
        GeminiCompactFallback,
        &["local_rewrite_gemini_compact_fallback"],
    ),
    (
        GeminiLiveError,
        &[
            "local_rewrite_gemini_live_error",
            "local_rewrite_gemini_live_sidecar_error",
            "local_rewrite_gemini_live_sidecar_session_error",
        ],
    ),
    (StreamRead, &["stream_read_error"]),
    (LocalWriter, &["local_writer_error"]),
    (
        UpstreamConnect,
        &[
            "upstream_connect_timeout",
            "upstream_connect_dns_error",
            "upstream_tls_handshake_error",
            "upstream_connect_error",
        ],
    ),
    (StateSave, &["state_save_error"]),
    (
        Persistence,
        &[
            "state_save_queue_backpressure",
            "continuation_journal_queue_backpressure",
        ],
    ),
    (SyncProbe, &["selection_skip_sync_probe"]),
    (ProbeBackpressure, &["profile_probe_refresh_backpressure"]),
];

fn has_any_marker(summary: &RuntimeDoctorSummary, markers: &[&str]) -> bool {
    markers
        .iter()
        .any(|marker| runtime_doctor_marker_count(summary, marker) > 0)
}

fn first_marker_diagnosis(
    summary: &RuntimeDoctorSummary,
    rules: &[(DiagnosisKind, &[&str])],
) -> Option<DiagnosisKind> {
    rules
        .iter()
        .find_map(|(diagnosis, markers)| has_any_marker(summary, markers).then_some(*diagnosis))
}

pub(super) fn diagnosis_kind(summary: &RuntimeDoctorSummary) -> DiagnosisKind {
    if !summary.pointer_exists {
        return NoPointer;
    }
    if !summary.log_exists {
        return NoLog;
    }
    if summary.line_count == 0 {
        return EmptyLog;
    }

    if let Some(diagnosis) = first_marker_diagnosis(summary, EARLY_DIAGNOSES) {
        return diagnosis;
    }
    if runtime_doctor_has_compact_exit(summary) {
        return CompactExitPaths;
    }
    if summary.compat_warning_count > 0 {
        return CompatWarning;
    }
    if summary.persisted_dead_continuations > 0 {
        return DeadContinuations;
    }
    if !summary.suspect_continuation_bindings.is_empty() {
        return SuspectContinuations;
    }
    if let Some(diagnosis) = first_marker_diagnosis(summary, LATER_DIAGNOSES) {
        return diagnosis;
    }
    if !summary.degraded_routes.is_empty() {
        return DegradedRoutes;
    }
    if !summary.orphan_managed_dirs.is_empty() {
        return OrphanDirs;
    }
    if runtime_doctor_marker_count(summary, "profile_probe_refresh_error") > 0 {
        return ProbeError;
    }
    if runtime_doctor_marker_count(summary, "profile_probe_refresh_start") > 0 {
        return ProbeActivity;
    }
    if runtime_doctor_marker_count(summary, "first_upstream_chunk") > 0
        && runtime_doctor_marker_count(summary, "first_local_chunk") == 0
    {
        return WriterStall;
    }
    if summary.runtime_broker_mismatch {
        return BrokerMismatch;
    }
    if summary.prodex_binary_mismatch {
        return BinaryMismatch;
    }
    if has_any_marker(summary, &["selection_pick", "selection_skip_current"]) {
        return Selection;
    }
    NoRecentFailure
}

pub(super) fn update_pressure(summary: &mut RuntimeDoctorSummary) {
    let selection = if has_any_marker(summary, SELECTION_MARKERS) {
        "elevated"
    } else {
        "low"
    };
    let transport = if has_any_marker(summary, TRANSPORT_MARKERS) {
        "elevated"
    } else {
        "low"
    };
    let persistence = if has_any_marker(
        summary,
        &[
            "state_save_error",
            "state_save_queue_backpressure",
            "continuation_journal_save_error",
            "continuation_journal_queue_backpressure",
        ],
    ) {
        "elevated"
    } else if runtime_doctor_marker_count(summary, "state_save_skipped") > 0 {
        "active"
    } else {
        "low"
    };
    let quota = if summary.stale_persisted_usage_snapshots > 0
        || runtime_doctor_top_facet(summary, "quota_source")
            .is_some_and(|value| value.starts_with("persisted_snapshot "))
        || has_any_marker(
            summary,
            &[
                "profile_probe_refresh_error",
                "profile_probe_refresh_backpressure",
                "selection_skip_sync_probe",
            ],
        ) {
        "stale_risk"
    } else if has_any_marker(
        summary,
        &["profile_probe_refresh_start", "profile_probe_refresh_ok"],
    ) {
        "active"
    } else {
        "low"
    };
    let startup = if !summary.orphan_managed_dirs.is_empty()
        || summary
            .marker_last_fields
            .get("runtime_proxy_startup_audit")
            .is_some_and(|fields| {
                ["missing_managed_dirs", "orphan_managed_dirs"]
                    .into_iter()
                    .any(|key| fields.get(key).is_some_and(|value| value != "0"))
            }) {
        "elevated"
    } else {
        "low"
    };

    summary.selection_pressure = selection.to_owned();
    summary.transport_pressure = transport.to_owned();
    summary.persistence_pressure = persistence.to_owned();
    summary.quota_freshness_pressure = quota.to_owned();
    summary.startup_audit_pressure = startup.to_owned();
}
