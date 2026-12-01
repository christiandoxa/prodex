use super::{PingResult, PingStatus};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::fmt::Write as _;
use std::time::Duration;
use terminal_ui::print_stdout_line;

const MAX_PING_REPORT_PROFILES: usize = 65_536;

#[derive(Serialize)]
struct PingSummaryJson<'a> {
    detail: String,
    effective_model: Option<&'a str>,
    effort: Option<&'a str>,
    latency_ms: u64,
    model: Option<&'a str>,
    profiles: Vec<PingResultJson<'a>>,
    provider: &'static str,
    requested_effort: Option<&'a str>,
    requested_model: Option<&'a str>,
    status: &'static str,
    summary: PingCountsJson,
}

#[derive(Serialize)]
struct PingCountsJson {
    auth_failures: usize,
    duration_ms: u64,
    exhausted: usize,
    healthy: usize,
    other_failures: usize,
    pool_usable: bool,
    profiles_discovered: usize,
    profiles_tested: usize,
    temporary_failures: usize,
}

#[derive(Serialize)]
struct PingResultJson<'a> {
    completion_latency_ms: Option<u64>,
    credential_validation: &'static str,
    detail: &'a str,
    effective_model: Option<&'a str>,
    effort: Option<&'a str>,
    first_response_latency_ms: Option<u64>,
    latency_ms: Option<u64>,
    model: Option<&'a str>,
    profile: &'a str,
    requested_effort: Option<&'a str>,
    requested_model: Option<&'a str>,
    status: &'static str,
}

pub(super) fn render_ping_result(result: &PingResult) -> Result<()> {
    print_stdout_line(&ping_result_text(result))?;
    Ok(())
}

fn ping_result_text(result: &PingResult) -> String {
    let (label, _) = result.status.report_labels();
    let first = result.first_response_latency_ms.map_or_else(
        || "unavailable".to_string(),
        |latency| format!("{latency}ms"),
    );
    let completion = result.latency_ms.unwrap_or_default();
    let model = result.model.as_deref().unwrap_or("configured/default");
    let effort = result.effort.as_deref().unwrap_or("configured/default");
    let effective = result.effective_model.as_deref().unwrap_or("unavailable");
    let profile = &result.profile;
    let mut text = format!(
        "{profile}  {label:<20} first={first} completion={completion}ms  requested={model} effort={effort} effective={effective}"
    );
    if result.status.is_failure() {
        text.push_str("\n  reason: ");
        text.push_str(&result.detail);
    }
    text
}

pub(super) fn render_ping_summary(
    results: &[PingResult],
    elapsed: Duration,
    json: bool,
) -> Result<()> {
    print_stdout_line(&ping_summary_text(results, elapsed, json)?)?;
    Ok(())
}

pub(super) fn ping_summary_text(
    results: &[PingResult],
    elapsed: Duration,
    json: bool,
) -> Result<String> {
    let total = results.len();
    ensure!(
        total <= MAX_PING_REPORT_PROFILES,
        "ping report supports at most {MAX_PING_REPORT_PROFILES} profiles"
    );
    let mut healthy = 0;
    let mut exhausted = 0;
    let mut auth_failures = 0;
    let mut temporary_failures = 0;
    let mut other_failures = 0;
    for result in results {
        match result.status {
            PingStatus::Pass => healthy += 1,
            PingStatus::QuotaExhausted => exhausted += 1,
            PingStatus::AuthFailed => auth_failures += 1,
            PingStatus::DnsFailed
            | PingStatus::TlsFailed
            | PingStatus::Timeout
            | PingStatus::RateLimited
            | PingStatus::UpstreamOverloaded => temporary_failures += 1,
            PingStatus::ModelUnavailable
            | PingStatus::ProtocolFailed
            | PingStatus::TurnFailed
            | PingStatus::ProcessFailed
            | PingStatus::SpawnFailed
            | PingStatus::Cancelled
            | PingStatus::UnexpectedResponse => other_failures += 1,
        }
    }
    let pool_usable = healthy > 0;
    let elapsed_ms = elapsed.as_millis();
    if !json {
        let mut text = String::new();
        for (label, value) in [
            ("Profiles discovered", total),
            ("Profiles tested", total),
            ("Healthy", healthy),
            ("Exhausted", exhausted),
            ("Auth failures", auth_failures),
            ("Temporary failures", temporary_failures),
            ("Other failures", other_failures),
        ] {
            writeln!(text, "{label}: {value}")?;
        }
        let usable = if pool_usable { "yes" } else { "no" };
        write!(
            text,
            "Total duration: {elapsed_ms}ms\nPool usable: {usable}"
        )?;
        return Ok(text);
    }

    let elapsed_ms = u64::try_from(elapsed_ms).context("ping report duration exceeds u64")?;
    let first = results.first();
    let model = first.and_then(|result| result.model.as_deref());
    let effort = first.and_then(|result| result.effort.as_deref());
    let profiles = results
        .iter()
        .map(ping_result_json)
        .collect::<Result<Vec<_>>>()?;
    let status = if healthy == total && pool_usable {
        "ok"
    } else {
        "failed"
    };
    Ok(serde_json::to_string(&PingSummaryJson {
        detail: format!("{healthy}/{total} profiles healthy"),
        effective_model: first.and_then(|result| result.effective_model.as_deref()),
        effort,
        latency_ms: elapsed_ms,
        model,
        profiles,
        provider: "openai",
        requested_effort: effort,
        requested_model: model,
        status,
        summary: PingCountsJson {
            auth_failures,
            duration_ms: elapsed_ms,
            exhausted,
            healthy,
            other_failures,
            pool_usable,
            profiles_discovered: total,
            profiles_tested: total,
            temporary_failures,
        },
    })?)
}

fn ping_result_json(result: &PingResult) -> Result<PingResultJson<'_>> {
    let first = result
        .first_response_latency_ms
        .map(u64::try_from)
        .transpose()
        .context("ping report first-response latency exceeds u64")?;
    let completion = result
        .latency_ms
        .map(u64::try_from)
        .transpose()
        .context("ping report completion latency exceeds u64")?;
    let credential_validation = match result.status {
        PingStatus::Pass => "valid",
        PingStatus::AuthFailed => "failed",
        _ => "unknown",
    };
    let (_, status) = result.status.report_labels();
    let model = result.model.as_deref();
    let effort = result.effort.as_deref();
    Ok(PingResultJson {
        completion_latency_ms: completion,
        credential_validation,
        detail: &result.detail,
        effective_model: result.effective_model.as_deref(),
        effort,
        first_response_latency_ms: first,
        latency_ms: completion,
        model,
        profile: &result.profile,
        requested_effort: effort,
        requested_model: model,
        status,
    })
}

impl PingStatus {
    fn report_labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Pass => ("OK", "ok"),
            Self::AuthFailed => ("AUTH_FAILED", "auth_failed"),
            Self::DnsFailed => ("DNS_FAILED", "dns_failed"),
            Self::TlsFailed => ("TLS_FAILED", "tls_failed"),
            Self::Timeout => ("TIMEOUT", "timeout"),
            Self::RateLimited => ("RATE_LIMITED", "rate_limited"),
            Self::QuotaExhausted => ("EXHAUSTED", "exhausted"),
            Self::UpstreamOverloaded => ("UPSTREAM_OVERLOADED", "upstream_overloaded"),
            Self::ModelUnavailable => ("MODEL_UNAVAILABLE", "model_unavailable"),
            Self::ProtocolFailed => ("PROTOCOL_FAILED", "protocol_failed"),
            Self::TurnFailed => ("TURN_FAILED", "turn_failed"),
            Self::ProcessFailed => ("PROCESS_FAILED", "process_failed"),
            Self::SpawnFailed => ("SPAWN_FAILED", "spawn_failed"),
            Self::Cancelled => ("CANCELLED", "cancelled"),
            Self::UnexpectedResponse => ("UNEXPECTED_RESPONSE", "unexpected_response"),
        }
    }
}

#[cfg(test)]
#[path = "ping_output/report_tests.rs"]
mod report_tests;
