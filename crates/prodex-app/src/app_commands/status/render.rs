use super::{
    StatusOverview, StatusResourceHistory, StatusResourceSnapshot, format_info_load_summary,
    format_info_pool_remaining, format_info_token_usage_summary,
};
use anyhow::{Result, ensure};
use chrono::{Local, TimeZone};
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Gauge, Paragraph, Sparkline, Wrap};
use std::num::NonZeroUsize;
use terminal_ui::{
    InfoRunwayEstimateDisplay, InfoRunwayResetDisplay, format_human_bytes, format_memory_percent,
    format_percent, format_relative_duration, format_status_runway_display, format_text_sparkline,
    format_token_efficiency, tui_border_style, tui_secondary_style, tui_title_style,
};

pub(super) fn render_status_dashboard(
    frame: &mut Frame<'_>,
    overview: Option<&StatusOverview>,
    resources: &StatusResourceSnapshot,
    history: &StatusResourceHistory,
    error: Option<&str>,
    refreshing: bool,
) {
    let area = frame.area();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(area);
    render_status_header(frame, rows[0], overview, refreshing);

    if rows[1].height < 14 || rows[1].width < 70 {
        render_compact_status(frame, rows[1], overview, resources, error);
    } else {
        let body = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(5), Constraint::Min(8)])
            .split(rows[1]);
        let quota = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(body[0]);
        render_quota_gauge(frame, quota[0], "5 HOUR", overview, true);
        render_quota_gauge(frame, quota[1], "WEEKLY", overview, false);

        let detail_direction = if body[1].width >= 100 {
            Direction::Horizontal
        } else {
            Direction::Vertical
        };
        let detail = Layout::default()
            .direction(detail_direction)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(body[1]);
        render_token_panel(frame, detail[0], overview);
        render_resource_panel(frame, detail[1], resources, history);
    }

    let footer = bar_presentation::status_footer_line(error);
    frame.render_widget(Paragraph::new(footer), rows[2]);
}

fn render_status_header(
    frame: &mut Frame<'_>,
    area: Rect,
    overview: Option<&StatusOverview>,
    refreshing: bool,
) {
    let line = bar_presentation::status_header_line(overview, refreshing);
    let header = Paragraph::new(line)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(tui_border_style()),
        )
        .alignment(Alignment::Center);
    frame.render_widget(header, area);
}

fn render_quota_gauge(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &'static str,
    overview: Option<&StatusOverview>,
    five_hour: bool,
) {
    let Some(overview) = overview else {
        frame.render_widget(
            Paragraph::new("loading quota…").block(status_block(title)),
            area,
        );
        return;
    };
    let window = if five_hour {
        overview.quota.five_hour
    } else {
        overview.quota.weekly
    };
    let Some(profile_count) = NonZeroUsize::new(window.profiles) else {
        frame.render_widget(
            Paragraph::new("quota unavailable").block(status_block(title)),
            area,
        );
        return;
    };
    let now = Local::now().timestamp();
    let absolute_reset = window.earliest_reset_at.and_then(|reset_at| {
        Local
            .timestamp_opt(reset_at, 0)
            .single()
            .map(|value| value.format("%m-%d %H:%M").to_string())
            .or_else(|| Some(reset_at.to_string()))
    });
    let gauge = status_quota_gauge(
        window.total_remaining,
        profile_count,
        window.earliest_reset_at.zip(absolute_reset.as_deref()),
        now,
    );
    frame.render_widget(
        Gauge::default()
            .block(status_block(title))
            .gauge_style(Style::default().fg(gauge.color))
            .ratio(gauge.ratio)
            .label(gauge.label),
        area,
    );
}

pub(super) struct StatusQuotaGauge {
    pub(super) ratio: f64,
    pub(super) color: Color,
    pub(super) label: String,
}

pub(super) fn status_quota_gauge(
    total_remaining: i64,
    profiles: NonZeroUsize,
    reset: Option<(i64, &str)>,
    now: i64,
) -> StatusQuotaGauge {
    let average = (total_remaining as f64 / profiles.get() as f64).clamp(0.0, 100.0);
    let percent = (average + 0.5) as u64;
    let reset_label = match reset {
        Some((at, absolute)) => {
            let relative = format_relative_duration(at.saturating_sub(now));
            format!("reset in {relative} ({absolute})")
        }
        None => "reset unknown".to_owned(),
    };
    StatusQuotaGauge {
        ratio: percent as f64 / 100.0,
        color: remaining_color(average),
        label: format!("{percent}% avg · pool {total_remaining}% · {reset_label}"),
    }
}

fn render_token_panel(frame: &mut Frame<'_>, area: Rect, overview: Option<&StatusOverview>) {
    let block = status_block("TOKEN USAGE · HISTORICAL");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let (lines, history_title) = token_presentation::status_token_panel_lines(overview);
    let Some(overview) = overview else {
        frame.render_widget(Paragraph::new(lines), inner);
        return;
    };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(4), Constraint::Min(2)])
        .split(inner);
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), rows[0]);
    frame.render_widget(
        Sparkline::default()
            .block(Block::default().title(history_title))
            .data(&overview.token_history)
            .style(Style::default().fg(Color::LightMagenta)),
        rows[1],
    );
}

fn render_resource_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    resources: &StatusResourceSnapshot,
    history: &StatusResourceHistory,
) {
    let block = status_block("PRODEX RESOURCES");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if !resources.available {
        frame.render_widget(
            Paragraph::new("process resources unavailable (Linux /proc required)"),
            inner,
        );
        return;
    }
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(2),
        ])
        .split(inner);
    let cpu = resources.cpu_percent.unwrap_or_default();
    frame.render_widget(
        Gauge::default()
            .block(Block::default().title(" CPU "))
            .gauge_style(Style::default().fg(remaining_color(100.0 - cpu)))
            .ratio((cpu / 100.0).clamp(0.0, 1.0))
            .label(format!("{cpu:.1}% host capacity")),
        rows[0],
    );
    let memory_percent =
        format_memory_percent(resources.resident_bytes, resources.memory_total_bytes);
    let details = vec![
        Line::from(format!(
            "RAM {} ({memory_percent}) · {} proc / {} runtime",
            format_human_bytes(resources.resident_bytes),
            resources.process_count,
            resources.runtime_process_count,
        )),
        Line::from(format!(
            "DISK R {}/s W {}/s · NET {} sockets RXq {} TXq {}",
            format_human_bytes(resources.disk_read_bytes_per_second),
            format_human_bytes(resources.disk_write_bytes_per_second),
            resources.socket_count,
            format_human_bytes(resources.network_rx_queue_bytes),
            format_human_bytes(resources.network_tx_queue_bytes),
        )),
    ];
    frame.render_widget(Paragraph::new(details), rows[1]);
    let charts = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(25),
            Constraint::Percentage(25),
            Constraint::Percentage(25),
            Constraint::Percentage(25),
        ])
        .split(rows[2]);
    let cpu_history = history.cpu.iter().copied().collect::<Vec<_>>();
    let memory_history = history.memory.iter().copied().collect::<Vec<_>>();
    let disk_history = history.disk.iter().copied().collect::<Vec<_>>();
    let network_history = history.network.iter().copied().collect::<Vec<_>>();
    for (area, title, data, color) in [
        (charts[0], "CPU", cpu_history.as_slice(), Color::LightCyan),
        (
            charts[1],
            "RAM",
            memory_history.as_slice(),
            Color::LightGreen,
        ),
        (
            charts[2],
            "DISK",
            disk_history.as_slice(),
            Color::LightYellow,
        ),
        (
            charts[3],
            "NET",
            network_history.as_slice(),
            Color::LightBlue,
        ),
    ] {
        frame.render_widget(
            Sparkline::default()
                .block(Block::default().title(format!(" {title} ")))
                .data(data)
                .style(Style::default().fg(color)),
            area,
        );
    }
}

fn render_compact_status(
    frame: &mut Frame<'_>,
    area: Rect,
    overview: Option<&StatusOverview>,
    resources: &StatusResourceSnapshot,
    error: Option<&str>,
) {
    let lines = match overview
        .map(|overview| status_fields(overview, resources))
        .transpose()
    {
        Ok(Some(fields)) => fields
            .into_iter()
            .map(|(label, value)| {
                Line::from(vec![
                    Span::styled(format!("{label}: "), tui_secondary_style()),
                    Span::raw(value),
                ])
            })
            .collect::<Vec<_>>(),
        Ok(None) => vec![Line::from(
            error
                .unwrap_or("collecting first status snapshot…")
                .to_string(),
        )],
        Err(error) => vec![Line::from(error.to_string())],
    };
    frame.render_widget(
        Paragraph::new(lines)
            .block(status_block("SUMMARY"))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn status_block(title: &'static str) -> Block<'static> {
    Block::default()
        .title(Line::from(Span::styled(
            format!(" {title} "),
            tui_title_style(),
        )))
        .borders(Borders::ALL)
        .border_style(tui_border_style())
}

pub(super) fn status_fields(
    overview: &StatusOverview,
    resources: &StatusResourceSnapshot,
) -> Result<Vec<(String, String)>> {
    let quota = &overview.quota;
    ensure!(
        quota.unavailable_profiles <= quota.compatible_profiles
            && quota.compatible_profiles <= overview.profile_count,
        "invalid status quota profile counts"
    );
    ensure!(
        resources
            .cpu_percent
            .is_none_or(|percent| resources.available && (0.0..=100.0).contains(&percent)),
        "invalid status CPU percentage"
    );
    ensure!(
        !resources.available || resources.runtime_process_count <= resources.process_count,
        "invalid status process counts"
    );
    let now = Local::now().timestamp();
    let five_hour_runway = status_runway(
        overview.quota.five_hour.profiles,
        overview.quota.five_hour.total_remaining,
        overview.quota.five_hour.earliest_reset_at,
        overview.five_hour_runway.as_ref(),
        now,
    );
    let weekly_runway = status_runway(
        overview.quota.weekly.profiles,
        overview.quota.weekly.total_remaining,
        overview.quota.weekly.earliest_reset_at,
        overview.weekly_runway.as_ref(),
        now,
    );
    let tokens = overview.token_summary.total;
    let [processes, memory, network, disk] = status_resource_fields(resources);
    Ok([
        (
            "Profile",
            format!(
                "runtime={}, configured={}, pool={}, quota-compatible={}, unavailable={}",
                overview.runtime_profile,
                overview.active_profile,
                overview.profile_count,
                quota.compatible_profiles,
                quota.unavailable_profiles,
            ),
        ),
        (
            "5h quota",
            format_info_pool_remaining(
                quota.five_hour.total_remaining,
                quota.five_hour.profiles,
                quota.five_hour.earliest_reset_at,
            ),
        ),
        ("5h runway", five_hour_runway),
        (
            "Weekly quota",
            format_info_pool_remaining(
                quota.weekly.total_remaining,
                quota.weekly.profiles,
                quota.weekly.earliest_reset_at,
            ),
        ),
        ("Weekly runway", weekly_runway),
        (
            "Token usage",
            format_info_token_usage_summary(&overview.token_summary),
        ),
        (
            "Token efficiency",
            format_token_efficiency(
                tokens.input_tokens,
                tokens.cached_input_tokens,
                tokens.output_tokens,
            ),
        ),
        (
            "Token history",
            format!(
                "{} {} → {}",
                format_text_sparkline(&overview.token_history),
                overview.token_first_at.as_deref().unwrap_or("-"),
                overview.token_last_at.as_deref().unwrap_or("-")
            ),
        ),
        ("Processes", processes),
        ("Memory", memory),
        ("Network", network),
        ("Disk I/O", disk),
        (
            "Recent load",
            format_info_load_summary(&overview.runtime_load, overview.runtime_process_count),
        ),
        ("Updated", overview.updated_at.clone()),
    ]
    .into_iter()
    .map(|(label, value)| (label.to_owned(), value))
    .collect())
}

fn status_resource_fields(resources: &StatusResourceSnapshot) -> [String; 4] {
    if !resources.available {
        return std::array::from_fn(|_| "unavailable".to_owned());
    }
    let cpu = resources
        .cpu_percent
        .map_or_else(|| "warming up".to_owned(), format_percent);
    [
        format!(
            "{} total, {} runtime; CPU {cpu}",
            resources.process_count, resources.runtime_process_count
        ),
        format!(
            "{} ({} host)",
            format_human_bytes(resources.resident_bytes),
            format_memory_percent(resources.resident_bytes, resources.memory_total_bytes)
        ),
        format!(
            "{} sockets; RX queue {}, TX queue {}",
            resources.socket_count,
            format_human_bytes(resources.network_rx_queue_bytes),
            format_human_bytes(resources.network_tx_queue_bytes)
        ),
        format!(
            "read {} total ({}/s), write {} total ({}/s)",
            format_human_bytes(resources.disk_read_bytes),
            format_human_bytes(resources.disk_read_bytes_per_second),
            format_human_bytes(resources.disk_write_bytes),
            format_human_bytes(resources.disk_write_bytes_per_second)
        ),
    ]
}

fn status_runway(
    profiles_with_data: usize,
    current_remaining: i64,
    earliest_reset_at: Option<i64>,
    estimate: Option<&super::InfoRunwayEstimate>,
    now: i64,
) -> String {
    let reset_text = earliest_reset_at.map(|timestamp| {
        (
            timestamp,
            prodex_quota::format_precise_reset_time(Some(timestamp)),
        )
    });
    let exhaust_text = estimate.map(|estimate| {
        (
            estimate,
            prodex_quota::format_precise_reset_time(Some(estimate.exhaust_at)),
        )
    });
    format_status_runway_display(
        profiles_with_data,
        current_remaining,
        reset_text
            .as_ref()
            .map(|(timestamp, text)| InfoRunwayResetDisplay {
                reset_at: *timestamp,
                reset_text: text,
            }),
        exhaust_text
            .as_ref()
            .map(|(estimate, text)| InfoRunwayEstimateDisplay {
                burn_per_hour: estimate.burn_per_hour,
                observed_profiles: estimate.observed_profiles,
                observed_span_seconds: estimate.observed_span_seconds,
                exhaust_at: estimate.exhaust_at,
                exhaust_text: text,
            }),
        now,
    )
}

fn remaining_color(remaining: f64) -> Color {
    if remaining <= 10.0 {
        Color::LightRed
    } else if remaining <= 25.0 {
        Color::LightYellow
    } else {
        Color::LightGreen
    }
}

#[path = "token_presentation.rs"]
mod token_presentation;

#[cfg(test)]
#[path = "token_presentation_tests.rs"]
mod token_presentation_tests;

#[path = "bar_presentation.rs"]
mod bar_presentation;

#[cfg(test)]
#[path = "bar_presentation_tests.rs"]
mod bar_presentation_tests;
