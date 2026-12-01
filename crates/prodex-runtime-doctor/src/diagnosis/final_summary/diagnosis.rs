use super::planning::{self, DiagnosisKind};
use crate::RuntimeDoctorSummary;
use crate::diagnosis::broker::runtime_doctor_broker_issue_diagnosis;
use crate::diagnosis::final_summary::compact::runtime_doctor_compact_exit_counts;
use crate::diagnosis::marker_accessors::{
    runtime_doctor_count_breakdown, runtime_doctor_marker_last_field as field,
    runtime_doctor_marker_last_usize_field, runtime_doctor_marker_scope,
};
use crate::diagnosis::next_steps::*;

const NO_RECENT_FAILURE: &str =
    "No recent overload or stream-failure markers were detected in the sampled runtime tail.";

pub(super) fn runtime_doctor_default_diagnosis(summary: &RuntimeDoctorSummary) -> String {
    let kind = planning::diagnosis_kind(summary);
    if !matches!(
        kind,
        DiagnosisKind::NoPointer | DiagnosisKind::NoLog | DiagnosisKind::EmptyLog
    ) && let Some(diagnosis) = runtime_doctor_broker_issue_diagnosis(summary)
    {
        return diagnosis;
    }

    match kind {
        DiagnosisKind::NoPointer => "No runtime log pointer has been created yet.".to_owned(),
        DiagnosisKind::NoLog => "Latest runtime log path does not exist.".to_owned(),
        DiagnosisKind::EmptyLog => "Latest runtime log is empty.".to_owned(),
        DiagnosisKind::ProxyOverloadBackoff => "Recent local proxy overload backoff was triggered.".to_owned(),
        DiagnosisKind::LanePressure => {
            let lane = field(summary, "runtime_proxy_lane_limit_reached", "lane").unwrap_or("unknown");
            let step = runtime_doctor_lane_pressure_next_step(summary);
            format!("Recent per-lane admission limit was triggered on {lane}. Next step: {step}")
        }
        DiagnosisKind::ActivePressure => {
            let step = runtime_doctor_active_pressure_next_step(summary);
            format!("Recent global active-request admission limit was triggered. Next step: {step}")
        }
        DiagnosisKind::QueueOverload => "Recent proxy saturation detected before commit.".to_owned(),
        DiagnosisKind::CircuitOpen => "Recent route-level circuit breaker opened; fresh selection is temporarily steering away from a degraded profile.".to_owned(),
        DiagnosisKind::CircuitHalfOpen => "Recent route-level circuit breaker entered half-open probing; fresh selection is cautiously testing a degraded profile before fully restoring it.".to_owned(),
        DiagnosisKind::WebsocketFrameTimeout => "Recent websocket reuse/connect path failed to produce a first upstream frame before the pre-commit deadline.".to_owned(),
        DiagnosisKind::WebsocketHoldTimeout => "Recent websocket pre-commit hold timed out before an upstream terminal frame arrived.".to_owned(),
        DiagnosisKind::WebsocketDnsTimeout => "Recent websocket DNS resolution timed out before upstream connect completed.".to_owned(),
        DiagnosisKind::WebsocketDnsReject => "Recent websocket DNS resolution work was rejected after the overflow queue saturated.".to_owned(),
        DiagnosisKind::WebsocketDnsOverflow => "Recent websocket DNS resolution overflow queueing was observed.".to_owned(),
        DiagnosisKind::WebsocketLocalPressure => "Recent websocket connect failed due local pressure before upstream commit.".to_owned(),
        DiagnosisKind::WebsocketConnectReject => {
            let step = runtime_doctor_websocket_connect_overflow_next_step(summary);
            format!("Recent websocket connect work was rejected after the overflow queue saturated. Next step: {step}")
        }
        DiagnosisKind::WebsocketConnectEnqueue => {
            let step = runtime_doctor_websocket_connect_overflow_next_step(summary);
            format!("Recent websocket connect overflow queueing was observed. Next step: {step}")
        }
        DiagnosisKind::WebsocketConnectDispatch => {
            let step = runtime_doctor_websocket_connect_overflow_next_step(summary);
            format!("Recent websocket connect overflow dispatch was observed. Next step: {step}")
        }
        DiagnosisKind::WebsocketTunnelFailure => "Recent websocket upstream proxy tunnel failed before the upstream websocket handshake completed. Next step: inspect HTTPS_PROXY/NO_PROXY and the proxy's CONNECT support.".to_owned(),
        DiagnosisKind::ProfileInflight => {
            let marker = "profile_inflight_saturated";
            let profile = field(summary, marker, "profile").unwrap_or("an eligible profile");
            let hard_limit = field(summary, marker, "hard_limit")
                .map(|limit| format!(" at hard limit {limit}"))
                .unwrap_or_default();
            let step = runtime_doctor_profile_inflight_saturated_next_step(summary);
            format!("Recent per-profile in-flight saturation blocked {profile}{hard_limit}. Next step: {step}")
        }
        DiagnosisKind::ProfileHealth => {
            let scope = runtime_doctor_marker_scope(summary, "profile_health", "profile", "route")
                .unwrap_or_else(|| "unknown route".to_owned());
            let score = field(summary, "profile_health", "score").unwrap_or("-");
            let reason = field(summary, "profile_health", "reason").unwrap_or("unknown_reason");
            let step = runtime_doctor_route_health_next_step(summary);
            format!("Recent route-specific health penalty is steering fresh selection away from {scope} (score {score}, reason {reason}). Next step: {step}")
        }
        DiagnosisKind::ProfileBadPairing => "Recent route-specific bad pairing memory is steering fresh selection away from a flaky account.".to_owned(),
        DiagnosisKind::ProfileAuthFailure => {
            let step = runtime_doctor_profile_auth_recovery_next_step(summary);
            format!("Recent profile auth recovery failed after an upstream unauthorized response. Next step: {step}")
        }
        DiagnosisKind::ProviderAuthFailure => {
            let marker = "local_rewrite_provider_auth_failure";
            let provider = field(summary, marker, "provider").unwrap_or("provider");
            let profile = field(summary, marker, "profile").unwrap_or("unknown");
            format!("Recent {provider} provider auth failure was observed for profile {profile}; refresh that provider login or API key before retrying.")
        }
        DiagnosisKind::CompactFallbackBlocked => "Recent compact lineage guard failed closed so a follow-up stayed owner-first until upstream continuity was proven dead.".to_owned(),
        DiagnosisKind::CompactPressureShed => "Recent pressure mode is shedding fresh compact requests to preserve continuation-heavy traffic.".to_owned(),
        DiagnosisKind::ChainDead => {
            let event = summary.latest_chain_event.as_deref().unwrap_or("inspect chain_dead_upstream_confirmed markers");
            format!("Recent previous_response_id chain was confirmed dead upstream after owner retries. Latest chain event: {event}.")
        }
        DiagnosisKind::StaleContinuation => {
            let reason = summary.latest_stale_continuation_reason.as_deref().unwrap_or("inspect stale_continuation markers");
            format!("Recent stale continuation was surfaced to Codex via fail-closed handling. Latest reason: {reason}.")
        }
        DiagnosisKind::ChainRetried => {
            let event = summary.latest_chain_event.as_deref().unwrap_or("inspect chain_retried_owner markers");
            format!("Recent continuation chain was retried on the owning profile before commit. Latest chain event: {event}.")
        }
        DiagnosisKind::PreviousResponseBlocked => {
            let marker = "previous_response_fresh_fallback_blocked";
            let reason = field(summary, marker, "reason").unwrap_or("inspect previous_response_fresh_fallback_blocked markers");
            let step = runtime_doctor_previous_response_fail_closed_next_step(summary);
            if super::continuations::runtime_doctor_has_context_dependent_fail_closed(summary) {
                format!("Recent context-dependent previous_response_id continuation failed closed before commit. Fresh replay is disabled to preserve continuity. Latest reason: {reason}. Next step: {step}")
            } else {
                let label = super::continuations::runtime_doctor_previous_response_continuation_label(summary, marker);
                format!("Recent {label} failed closed before commit. Fresh replay is disabled for stale continuation handling. Latest reason: {reason}. Next step: {step}")
            }
        }
        DiagnosisKind::PreviousResponseFallback => {
            let marker = "previous_response_fresh_fallback";
            let label = super::continuations::runtime_doctor_previous_response_continuation_label(summary, marker);
            let reason = field(summary, marker, "reason").unwrap_or("inspect previous_response_fresh_fallback markers");
            format!("Legacy previous_response recovery marker was observed for {label}, but current runtime should fail closed instead of treating this as recoverable. Latest reason: {reason}. Restart active prodex/codex sessions if this came from a live broker.")
        }
        DiagnosisKind::PreviousResponseNotFound => {
            let counts = runtime_doctor_count_breakdown(&summary.previous_response_not_found_by_route);
            format!("Recent previous_response_id continuity failures were observed: {counts}.")
        }
        DiagnosisKind::CompactFinalFailure => {
            let exit = field(summary, "compact_final_failure", "exit").unwrap_or("-");
            let reason = field(summary, "compact_final_failure", "reason").unwrap_or("-");
            let step = runtime_doctor_compact_final_failure_next_step(summary);
            format!("Recent compact final failure exited via {exit} with reason {reason}. Next step: {step}")
        }
        DiagnosisKind::CompactExitPaths => {
            let exits = runtime_doctor_compact_exit_counts(summary);
            if exits.is_empty() {
                NO_RECENT_FAILURE.to_owned()
            } else {
                let counts = runtime_doctor_count_breakdown(&exits);
                format!("Recent compact exit paths were logged: {counts}.")
            }
        }
        DiagnosisKind::CompatWarning => {
            let client = summary.top_client.as_deref().or(summary.top_client_family.as_deref()).unwrap_or("unknown client");
            let warning = summary.top_compat_warning.as_deref().unwrap_or("inspect compat_warning markers");
            format!("Recent compatibility warnings were observed for {client}: {warning}.")
        }
        DiagnosisKind::DeadContinuations => {
            let dead = summary.persisted_dead_continuations;
            format!("Some persisted continuations are currently dead and will be pruned: {dead}.")
        }
        DiagnosisKind::SuspectContinuations => {
            let suspects = summary.suspect_continuation_bindings.join(", ");
            format!("Some persisted continuations are currently suspect: {suspects}.")
        }
        DiagnosisKind::WebsocketWatchdog => "Recent websocket session reuse degraded before a terminal event; fresh reuse may be steering away from that profile.".to_owned(),
        DiagnosisKind::AuthRecovered => {
            let step = runtime_doctor_profile_auth_recovery_next_step(summary);
            format!("Recent profile auth recovered after an upstream unauthorized response. Next step: {step}")
        }
        DiagnosisKind::PrecommitBudget => "Recent candidate selection exhausted before commit.".to_owned(),
        DiagnosisKind::QuotaHardening => "Recent quota hardening skipped near-exhausted sends or passed through upstream usage-limit responses.".to_owned(),
        DiagnosisKind::GeminiQuotaRetry => {
            let profile = field(summary, "local_rewrite_gemini_quota_rotate", "profile")
                .or_else(|| field(summary, "local_rewrite_gemini_rate_limit_retry", "profile"))
                .unwrap_or("unknown");
            format!("Recent Gemini quota or rate-limit recovery was observed for profile {profile} before commit; OAuth profile rotation/retry kept the Codex-facing request recoverable.")
        }
        DiagnosisKind::ProviderModelFallback => {
            let marker = "local_rewrite_provider_model_fallback";
            let provider = field(summary, marker, "provider").unwrap_or("provider");
            let from = field(summary, marker, "from_model").unwrap_or("-");
            let to = field(summary, marker, "to_model").unwrap_or("-");
            format!("Recent {provider} model fallback was used before commit ({from} -> {to}).")
        }
        DiagnosisKind::GeminiStreamRetry => {
            let reason = field(summary, "local_rewrite_gemini_invalid_stream_retry", "reason")
                .or_else(|| field(summary, "local_rewrite_gemini_invalid_stream_model_fallback", "reason"))
                .unwrap_or("invalid_stream");
            format!("Recent Gemini stream produced an invalid pre-commit prefix ({reason}); Prodex retried or fell back before exposing it to Codex.")
        }
        DiagnosisKind::GeminiCompactFallback => {
            let reason = field(summary, "local_rewrite_gemini_compact_fallback", "reason").unwrap_or("unknown");
            format!("Recent Gemini semantic compact failed before commit, so Prodex preserved continuity with the bounded local fallback. Latest reason: {reason}.")
        }
        DiagnosisKind::GeminiLiveError => "Recent Gemini Live bridge errors were observed; inspect local_rewrite_gemini_live_* markers for the failing profile/request.".to_owned(),
        DiagnosisKind::StreamRead => "Recent upstream stream read failure detected after commit.".to_owned(),
        DiagnosisKind::LocalWriter => "Recent local writer failure detected while forwarding an upstream stream.".to_owned(),
        DiagnosisKind::UpstreamConnect => "Recent upstream connect failures detected.".to_owned(),
        DiagnosisKind::StateSave => "Recent runtime state save failures detected.".to_owned(),
        DiagnosisKind::Persistence => {
            let step = runtime_doctor_persistence_backpressure_next_step(summary);
            format!("Recent background persistence queue backpressure was detected. Next step: {step}")
        }
        DiagnosisKind::SyncProbe => {
            let route = field(summary, "selection_skip_sync_probe", "route").unwrap_or("unknown");
            let step = runtime_doctor_sync_probe_skip_next_step(summary);
            format!("Recent fresh selection skipped inline quota probing on route {route} under pressure mode. Next step: {step}")
        }
        DiagnosisKind::ProbeBackpressure => {
            let marker = "profile_probe_refresh_backpressure";
            let profile = field(summary, marker, "profile").unwrap_or("unknown");
            let backlog = runtime_doctor_marker_last_usize_field(summary, marker, "backlog")
                .or(summary.profile_probe_refresh_backlog)
                .map(|value| format!(" with backlog {value}"))
                .unwrap_or_default();
            let step = runtime_doctor_probe_refresh_backpressure_next_step(summary);
            format!("Recent background quota refresh queue backpressure was detected for profile {profile}{backlog}. Next step: {step}")
        }
        DiagnosisKind::DegradedRoutes => {
            let routes = summary.degraded_routes.join(", ");
            format!("Persisted degraded runtime routes are still active: {routes}")
        }
        DiagnosisKind::OrphanDirs => {
            let orphans = summary.orphan_managed_dirs.join(", ");
            format!("Orphan managed profile directories were detected: {orphans}")
        }
        DiagnosisKind::ProbeError => "Recent background quota refresh failures detected; fresh selection may rely on stale quota snapshots.".to_owned(),
        DiagnosisKind::ProbeActivity => "Background quota refresh activity was detected; inspect the last marker for the most recent profile refresh.".to_owned(),
        DiagnosisKind::WriterStall => "Likely writer stall: upstream produced data but the local writer did not emit a first chunk in the sampled tail.".to_owned(),
        DiagnosisKind::BrokerMismatch => "A running runtime broker uses a different prodex binary than this command; restart active prodex/codex sessions so the patched runtime is loaded.".to_owned(),
        DiagnosisKind::BinaryMismatch => "Multiple prodex binaries on PATH differ by version or hash; align installs so new sessions use the patched runtime.".to_owned(),
        DiagnosisKind::Selection => "Recent selection decisions were logged; inspect the last marker for why a profile was picked or skipped.".to_owned(),
        DiagnosisKind::NoRecentFailure => NO_RECENT_FAILURE.to_owned(),
    }
}
