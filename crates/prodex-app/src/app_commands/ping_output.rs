use super::{PingProbeOptions, PingResult, PingStatus};
use anyhow::{Context, Result, ensure};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Widget, Wrap};
use serde::Serialize;
use std::fmt::Write as _;
use std::io;
use std::time::{Duration, Instant};
use terminal_ui::{
    print_blank_line, print_stdout_line, tui_border_style, tui_detail_style, tui_error_style,
    tui_hint_style, tui_success_style, tui_title_style, wrap_text,
};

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

pub(super) enum PingOutput {
    Json,
    Plain,
    Tui(PingTui),
}

impl PingOutput {
    pub(super) fn start(
        json: bool,
        interactive: bool,
        options: &PingProbeOptions,
        total: usize,
        started: Instant,
    ) -> Result<Self> {
        if json {
            return Ok(Self::Json);
        }
        if interactive
            && crossterm::terminal::size().is_ok_and(|(width, height)| width > 0 && height > 0)
            && let Some(terminal) = crate::try_inline_terminal(io::stdout(), 6)
        {
            let mut tui = PingTui {
                terminal,
                selection: format!(
                    "Model: {}   Effort: {}",
                    options.model.as_deref().unwrap_or("configured/default"),
                    options.effort.as_deref().unwrap_or("configured/default"),
                ),
                total,
                completed: 0,
                healthy: 0,
                started,
            };
            if tui.draw(false).is_ok() {
                return Ok(Self::Tui(tui));
            }
        }
        print_stdout_line("OpenAI application ping")?;
        Ok(Self::Plain)
    }

    pub(super) fn record(&mut self, result: &PingResult) -> Result<()> {
        match self {
            Self::Json => Ok(()),
            Self::Plain => Ok(print_stdout_line(&ping_result_text(result))?),
            Self::Tui(tui) => tui.record(result),
        }
    }

    pub(super) fn finish(self, results: &[PingResult], elapsed: Duration) -> Result<()> {
        match self {
            Self::Tui(mut tui) => {
                tui.draw(true)?;
                print_blank_line()?;
            }
            output => print_stdout_line(&ping_summary_text(
                results,
                elapsed,
                matches!(output, Self::Json),
            )?)?,
        }
        Ok(())
    }
}

pub(super) struct PingTui {
    terminal: Terminal<CrosstermBackend<io::Stdout>>,
    selection: String,
    total: usize,
    completed: usize,
    healthy: usize,
    started: Instant,
}

impl PingTui {
    pub(super) fn draw(&mut self, finished: bool) -> Result<()> {
        let (phase, style) = match self.total {
            0 => ("No OpenAI profiles", tui_error_style()),
            _ if !finished => ("Probing OpenAI profiles", tui_hint_style()),
            _ if self.healthy == self.total => ("Completed", tui_success_style()),
            _ => ("Completed with failures", tui_error_style()),
        };
        let progress = format!(
            "{phase}   {}/{}   {:.1}s",
            self.completed,
            self.total,
            self.started.elapsed().as_secs_f64(),
        );
        let mut counts = format!(
            "Healthy: {}   Failed: {}",
            self.healthy,
            self.completed - self.healthy,
        );
        if finished {
            let usable = if self.healthy > 0 { "yes" } else { "no" };
            write!(counts, "   Pool usable: {usable}")?;
        }
        self.terminal.draw(|frame| {
            let area = frame.area();
            let panel = Paragraph::new(vec![
                Line::styled(progress, style),
                Line::from(self.selection.as_str()),
                Line::styled(counts, tui_detail_style()),
            ])
            .block(
                Block::bordered()
                    .border_style(tui_border_style())
                    .title(Span::styled("Prodex Ping", tui_title_style())),
            )
            .wrap(Wrap { trim: true });
            frame.render_widget(panel, area);
            if finished {
                frame.set_cursor_position((area.left(), area.bottom().saturating_sub(1)));
            }
        })?;
        Ok(())
    }

    fn record(&mut self, result: &PingResult) -> Result<()> {
        let size = self.terminal.size()?;
        ensure!(
            size.width > 0 && size.height > 0,
            "ping terminal has no drawable area"
        );
        self.terminal.autoresize()?;
        let width = usize::from(size.width);
        let (label, _) = result.status.report_labels();
        let heading = format!("{label}  {}", result.profile).replace(char::is_control, " ");
        let style = if result.status.is_failure() {
            tui_error_style()
        } else {
            tui_success_style()
        };
        let mut lines = wrap_text(&heading, width)
            .into_iter()
            .map(|line| Line::styled(line, style))
            .collect::<Vec<_>>();
        let details = format!(
            "First response: {}   Completion: {}   Effective model: {}",
            ping_latency(result.first_response_latency_ms),
            ping_latency(result.latency_ms),
            result.effective_model.as_deref().unwrap_or("unavailable"),
        );
        let reason = result
            .status
            .is_failure()
            .then(|| format!("Reason: {}", result.detail));
        for text in std::iter::once(details).chain(reason) {
            let text = text.replace(char::is_control, " ");
            let detail_width = width.saturating_sub(2).max(1);
            for line in wrap_text(&text, detail_width) {
                lines.push(Line::styled(format!("  {line}"), tui_detail_style()));
            }
        }
        let height = u16::try_from(lines.len()).context("ping result exceeds terminal capacity")?;
        self.terminal.insert_before(height, |buffer| {
            Paragraph::new(lines).render(buffer.area, buffer);
        })?;
        self.completed += 1;
        self.healthy += usize::from(result.status == PingStatus::Pass);
        self.draw(false)
    }
}

fn ping_latency(latency: Option<u128>) -> String {
    latency.map_or_else(|| "unavailable".to_owned(), |value| format!("{value}ms"))
}

fn ping_result_text(result: &PingResult) -> String {
    let (label, _) = result.status.report_labels();
    let first = ping_latency(result.first_response_latency_ms);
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
