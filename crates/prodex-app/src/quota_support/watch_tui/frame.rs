use super::frame_data::{build_all_quota_watch_tui_row, quota_watch_profile_fields};
use super::*;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph};
use terminal_ui::{
    pad_cell, tui_border_style, tui_connected_footer_block, tui_connected_separator_line,
    tui_detail_style, tui_error_style, tui_muted_style, tui_success_style, tui_title_style,
};

pub(crate) struct AllQuotaWatchTuiFrame {
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) overview_fields: Vec<(String, String)>,
    pub(crate) table: Option<AllQuotaWatchTuiTable>,
    pub(crate) footer: String,
}

pub(crate) struct AllQuotaWatchTuiTable {
    pub(crate) rows: Vec<AllQuotaWatchTuiRow>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AllQuotaWatchTuiRow {
    pub(crate) profile: String,
    pub(crate) current: String,
    pub(crate) auth: String,
    pub(crate) account: String,
    pub(crate) plan: String,
    pub(crate) status: String,
    pub(crate) remaining: String,
    pub(crate) detail: Option<String>,
}

pub(crate) fn build_all_quota_watch_tui_frame(
    snapshot: &AllQuotaWatchSnapshot,
    layout: AllQuotaWatchLayout,
) -> AllQuotaWatchTuiFrame {
    let (body, overview_fields, table, scroll_range) = match snapshot {
        AllQuotaWatchSnapshot::Reports { reports, .. } => {
            let filtered_reports =
                filter_quota_reports_by_provider(reports, layout.provider_filter);
            let sorted_indexes = sorted_quota_report_indexes_by(&filtered_reports, layout.sort);
            let window = quota_watch_tui_window_plan(
                &filtered_reports,
                &sorted_indexes,
                layout.detail,
                layout.max_lines,
                layout.scroll_offset,
                layout.total_width,
            );
            let scroll_range = quota_watch_scroll_range(&RenderedQuotaReportWindow {
                output: String::new(),
                shown_profiles: window.shown,
                total_profiles: filtered_reports.len(),
                start_profile: window.start,
                hidden_before: window.start,
                hidden_after: filtered_reports.len() - window.start - window.shown,
            });
            (
                String::new(),
                quota_watch_tui_overview_fields(&filtered_reports),
                Some(build_all_quota_watch_tui_table(
                    &filtered_reports,
                    layout,
                    &sorted_indexes,
                    window.start,
                    window.shown,
                )),
                scroll_range,
            )
        }
        AllQuotaWatchSnapshot::Loading { updated } => (
            "Quota".to_string(),
            quota_watch_status_fields("Loading quota data...", updated),
            None,
            None,
        ),
        AllQuotaWatchSnapshot::Empty { updated } => (
            "Quota".to_string(),
            quota_watch_status_fields("No profiles configured", updated),
            None,
            None,
        ),
        AllQuotaWatchSnapshot::Error { updated, message } => (
            "Quota".to_string(),
            quota_watch_status_fields(message, updated),
            None,
            None,
        ),
    };
    let provider_hint = if layout.provider_filter_locked {
        "provider fixed"
    } else {
        "f provider"
    };
    AllQuotaWatchTuiFrame {
        title: "Prodex Quota".to_string(),
        body,
        overview_fields,
        table,
        footer: format!(
            "{}u update | s sort {} | filter {} | {} | j/k scroll | q quit",
            scroll_range
                .map(|range| format!("{range} | "))
                .unwrap_or_default(),
            layout.sort.label(),
            layout.provider_filter.label(),
            provider_hint
        ),
    }
}

fn quota_watch_tui_overview_fields(reports: &[QuotaReport]) -> Vec<(String, String)> {
    let mut fields = quota_pool_summary_fields(reports);
    if fields
        .first()
        .is_some_and(|(label, _)| label == "Available")
        && fields
            .get(1)
            .is_some_and(|(label, _)| label == "Last Updated")
    {
        let updated = fields.remove(1).1;
        fields[0].1 = format!("{} | updated {updated}", fields[0].1);
    }
    fields
}

fn quota_watch_status_fields(message: &str, updated: &str) -> Vec<(String, String)> {
    vec![
        ("Status".to_string(), message.to_string()),
        ("Last Updated".to_string(), updated.to_string()),
    ]
}

fn build_all_quota_watch_tui_table(
    reports: &[QuotaReport],
    layout: AllQuotaWatchLayout,
    sorted_indexes: &[usize],
    start_profile: usize,
    shown_profiles: usize,
) -> AllQuotaWatchTuiTable {
    let rows = sorted_indexes
        .iter()
        .copied()
        .skip(start_profile)
        .take(shown_profiles)
        .map(|index| build_all_quota_watch_tui_row(&reports[index], layout.detail))
        .collect::<Vec<_>>();
    AllQuotaWatchTuiTable { rows }
}

pub(crate) fn build_profile_quota_watch_tui_frame(
    profile_name: &str,
    updated: &str,
    quota_result: std::result::Result<ProviderQuotaSnapshot, String>,
    detail: bool,
) -> AllQuotaWatchTuiFrame {
    let (body, overview_fields) = match quota_result {
        Ok(snapshot) => (
            format!("Quota {profile_name}"),
            quota_watch_profile_fields(updated, &snapshot, detail),
        ),
        Err(err) => (
            format!("Quota {profile_name}"),
            quota_watch_status_fields(&err, updated),
        ),
    };
    AllQuotaWatchTuiFrame {
        title: format!("Prodex Quota {profile_name}"),
        body,
        overview_fields,
        table: None,
        footer: format!(
            "refresh {}s | q quit",
            quota_watch_refresh_duration().as_secs()
        ),
    }
}

pub(crate) fn render_all_quota_watch_tui(
    frame: &mut ratatui::Frame<'_>,
    data: &AllQuotaWatchTuiFrame,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(3)])
        .split(frame.area());

    let body_block = Block::default()
        .title(Line::styled(data.title.as_str(), tui_title_style()))
        .borders(Borders::TOP | Borders::LEFT | Borders::RIGHT)
        .border_style(tui_border_style());
    let body_area = body_block.inner(chunks[0]);
    frame.render_widget(body_block, chunks[0]);

    if let Some(table) = &data.table {
        let overview_height =
            quota_watch_overview_height(data.overview_fields.len(), body_area.height);
        let body_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(overview_height),
                Constraint::Length(1),
                Constraint::Min(1),
            ])
            .split(body_area);
        let overview = Paragraph::new(quota_watch_fields_text(&data.body, &data.overview_fields))
            .wrap(ratatui::widgets::Wrap { trim: false });
        frame.render_widget(overview, body_chunks[0]);
        render_quota_watch_connected_separator(frame, chunks[0], body_chunks[1].y);
        render_all_quota_watch_tui_table(frame, body_chunks[2], table);
    } else if !data.overview_fields.is_empty() {
        let body = Paragraph::new(quota_watch_fields_text(&data.body, &data.overview_fields))
            .wrap(ratatui::widgets::Wrap { trim: false });
        frame.render_widget(body, body_area);
    } else {
        let body = Paragraph::new(quota_human_tui_text(&data.body))
            .wrap(ratatui::widgets::Wrap { trim: false });
        frame.render_widget(body, body_area);
    }

    let footer = Paragraph::new(Line::styled(data.footer.as_str(), tui_title_style()))
        .block(tui_connected_footer_block(tui_border_style()));
    frame.render_widget(footer, chunks[1]);
}

fn render_quota_watch_connected_separator(frame: &mut ratatui::Frame<'_>, outer: Rect, y: u16) {
    frame.render_widget(
        Paragraph::new(Line::styled(
            tui_connected_separator_line(outer.width),
            tui_border_style(),
        )),
        Rect {
            x: outer.x,
            y,
            width: outer.width,
            height: 1,
        },
    );
}

fn render_all_quota_watch_tui_table(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    table: &AllQuotaWatchTuiTable,
) {
    let text = quota_watch_table_text_with_width(table, area.width.into());
    let widget = Paragraph::new(text).wrap(ratatui::widgets::Wrap { trim: false });
    frame.render_widget(widget, area);
}

pub(crate) fn quota_watch_overview_height(field_count: usize, max_height: u16) -> u16 {
    field_count.min(usize::from(max_height)) as u16
}

#[cfg(test)]
pub(crate) fn quota_watch_table_text(table: &AllQuotaWatchTuiTable) -> Text<'static> {
    quota_watch_table_text_with_width(table, 120)
}

pub(crate) fn quota_watch_table_text_with_width(
    table: &AllQuotaWatchTuiTable,
    total_width: usize,
) -> Text<'static> {
    let columns = quota_watch_table_columns(total_width);
    let mut lines = vec![quota_watch_table_header_line(columns)];
    for (index, row) in table.rows.iter().enumerate() {
        if index > 0 {
            lines.push(Line::raw(""));
        }
        lines.push(quota_watch_table_main_line(row, columns));
        if let Some(detail) = &row.detail {
            lines.push(Line::styled(detail.clone(), tui_detail_style()));
        }
    }
    Text::from(lines)
}

#[derive(Clone, Copy)]
struct QuotaWatchColumns {
    profile: usize,
    current: usize,
    auth: usize,
    account: usize,
    plan: usize,
    status: usize,
    remaining: usize,
}

fn quota_watch_table_columns(total_width: usize) -> QuotaWatchColumns {
    let mut widths = if total_width >= 96 {
        [24, 3, 7, 24, 8, 15]
    } else {
        [16, 3, 6, 16, 6, 11]
    };
    let available = total_width.saturating_sub(widths.len());
    let remaining_floor: usize = match total_width {
        64.. => 18,
        40..=63 => 12,
        _ => 8,
    };
    let fixed_budget = available
        .saturating_sub(remaining_floor.min(available.saturating_sub(widths.len()).max(1)));
    let mut fixed_width = widths.iter().sum::<usize>();
    while fixed_width > fixed_budget {
        let Some((index, &width)) = widths.iter().enumerate().max_by_key(|(_, width)| *width)
        else {
            break;
        };
        if width <= 1 {
            break;
        }
        widths[index] -= 1;
        fixed_width -= 1;
    }
    let [profile, current, auth, account, plan, status] = widths;
    QuotaWatchColumns {
        profile,
        current,
        auth,
        account,
        plan,
        status,
        remaining: available.saturating_sub(fixed_width).max(1),
    }
}

fn quota_watch_table_header_line(columns: QuotaWatchColumns) -> Line<'static> {
    Line::styled(
        format!(
            "{} {} {} {} {} {} {}",
            quota_watch_table_cell_text("PROFILE", columns.profile),
            quota_watch_table_cell_text("CUR", columns.current),
            quota_watch_table_cell_text("AUTH", columns.auth),
            quota_watch_table_cell_text("ACCOUNT", columns.account),
            quota_watch_table_cell_text("PLAN", columns.plan),
            quota_watch_table_cell_text("STATUS", columns.status),
            quota_watch_table_cell_text("REMAINING", columns.remaining),
        ),
        tui_title_style(),
    )
}

fn quota_watch_table_main_line(
    row: &AllQuotaWatchTuiRow,
    columns: QuotaWatchColumns,
) -> Line<'static> {
    let status = &row.status;
    let cell = quota_watch_table_cell_text;
    Line::from(vec![
        Span::raw(cell(&row.profile, columns.profile)),
        Span::raw(" "),
        Span::raw(cell(&row.current, columns.current)),
        Span::raw(" "),
        Span::raw(cell(&row.auth, columns.auth)),
        Span::raw(" "),
        Span::raw(cell(&row.account, columns.account)),
        Span::raw(" "),
        Span::raw(cell(&row.plan, columns.plan)),
        Span::raw(" "),
        Span::styled(
            cell(status, columns.status),
            quota_watch_status_style(status),
        ),
        Span::raw(" "),
        Span::raw(cell(&row.remaining, columns.remaining)),
    ])
}

fn quota_watch_table_cell_text(value: &str, width: usize) -> String {
    pad_cell(value.trim(), width)
}

fn quota_watch_status_style(status: &str) -> Style {
    status_style(status).unwrap_or_default()
}

fn status_style(status: &str) -> Option<Style> {
    if status.contains("Blocked") || status.contains("Error") {
        Some(tui_error_style())
    } else if status.contains("Ready") || status.contains("healthy") {
        Some(tui_success_style())
    } else {
        None
    }
}

fn quota_watch_fields_text(title: &str, fields: &[(String, String)]) -> Text<'static> {
    let mut lines = Vec::new();
    if !title.is_empty() {
        lines.push(Line::styled(title.to_string(), tui_title_style()));
    }
    lines.extend(fields.iter().map(|(label, value)| {
        Line::from(vec![
            Span::styled(format!("{label}:"), tui_title_style()),
            Span::raw(" "),
            Span::raw(value.clone()),
        ])
    }));
    Text::from(lines)
}

pub(crate) fn quota_human_tui_text(output: &str) -> Text<'_> {
    Text::from(
        output
            .lines()
            .map(|line| Line::from(quota_human_tui_spans(line)))
            .collect::<Vec<_>>(),
    )
}

pub(crate) fn quota_human_tui_spans(line: &str) -> Vec<Span<'_>> {
    let trimmed = line.trim_start();
    let style =
        if line.starts_with("== ") || line.starts_with("Quota ") || line.ends_with("profiles") {
            tui_title_style()
        } else if let Some((label, value)) = quota_field_spans(line, trimmed) {
            return vec![
                Span::styled(label, tui_title_style()),
                Span::raw(" "),
                Span::raw(value),
            ];
        } else if line
            .chars()
            .all(|character| character == '-' || character.is_whitespace())
        {
            tui_muted_style()
        } else if let Some(style) = status_style(line) {
            style
        } else if ["thin", "critical", "exhausted"]
            .into_iter()
            .any(|word| line.contains(word))
        {
            tui_error_style()
        } else if line.starts_with("PROFILE") {
            Style::default().add_modifier(Modifier::BOLD)
        } else if [
            "workspace:",
            "error:",
            "resets:",
            "status:",
            "reset credits:",
        ]
        .into_iter()
        .any(|prefix| trimmed.starts_with(prefix))
        {
            tui_detail_style()
        } else if trimmed.starts_with("press ") {
            tui_muted_style()
        } else {
            Style::default()
        };
    vec![Span::styled(line, style)]
}

fn quota_field_spans<'a>(line: &'a str, trimmed: &'a str) -> Option<(&'a str, &'a str)> {
    let (label, value) = trimmed.split_once(':')?;
    if !matches!(
        label,
        "Available"
            | "Last Updated"
            | "5h remaining pool"
            | "Weekly remaining pool"
            | "Remaining pool"
            | "Account"
            | "Plan"
            | "Status"
            | "Main"
            | "5h"
            | "Weekly"
            | "Reset credits"
            | "Auth"
            | "Provider"
            | "Reset"
            | "Project"
            | "Bucket"
            | "Quota"
            | "Rate groups"
            | "Model groups"
            | "Admin API"
            | "Model provider"
            | "Source"
    ) {
        return None;
    }
    Some((&line[..line.len() - value.len()], value.trim_start()))
}

pub(crate) fn quota_watch_tui_table_lines(
    terminal_height: u16,
    overview_field_count: usize,
) -> Option<usize> {
    let body_lines = usize::from(terminal_height).saturating_sub(4);
    let overview_lines = overview_field_count.min(body_lines);
    Some(body_lines.saturating_sub(overview_lines + 1).max(1))
}

pub(crate) fn quota_watch_snapshot_overview_field_count(
    snapshot: &AllQuotaWatchSnapshot,
    provider_filter: QuotaProviderFilter,
) -> usize {
    match snapshot {
        AllQuotaWatchSnapshot::Reports { reports, .. } => quota_watch_tui_overview_fields(
            &filter_quota_reports_by_provider(reports, provider_filter),
        )
        .len(),
        AllQuotaWatchSnapshot::Loading { .. }
        | AllQuotaWatchSnapshot::Empty { .. }
        | AllQuotaWatchSnapshot::Error { .. } => 2,
    }
}

#[derive(Debug, PartialEq, Eq)]
struct WindowPlan {
    start: usize,
    shown: usize,
    max_scroll: usize,
}

fn quota_watch_tui_window_plan(
    reports: &[QuotaReport],
    sorted_indexes: &[usize],
    detail: bool,
    max_lines: Option<usize>,
    start_profile: usize,
    total_width: usize,
) -> WindowPlan {
    let count = sorted_indexes.len();
    let start = start_profile.min(count);
    let Some(max_lines) = max_lines else {
        return WindowPlan {
            start,
            shown: count - start,
            max_scroll: 0,
        };
    };
    let row_lines = if detail {
        sorted_indexes
            .iter()
            .map(|&index| quota_watch_tui_row_line_count(&reports[index], total_width))
            .collect()
    } else {
        vec![1; count]
    };
    window_plan(&row_lines, max_lines, start)
}

fn window_plan(rows: &[usize], max_lines: usize, start: usize) -> WindowPlan {
    let shown = visible_rows(rows[start..].iter().copied(), max_lines);
    let suffix = visible_rows(rows.iter().rev().copied(), max_lines);
    WindowPlan {
        start,
        shown,
        max_scroll: (rows.len() - suffix).min(rows.len().saturating_sub(1)),
    }
}

fn visible_rows(rows: impl Iterator<Item = usize>, max_lines: usize) -> usize {
    let mut remaining = max_lines.saturating_sub(1);
    let mut shown = 0;
    for row_lines in rows {
        let cost = row_lines.saturating_add(usize::from(shown > 0));
        if cost > remaining {
            break;
        }
        remaining -= cost;
        shown += 1;
    }
    shown
}

fn quota_watch_tui_row_line_count(report: &QuotaReport, total_width: usize) -> usize {
    let width = total_width.max(1);
    let detail_lines = build_all_quota_watch_tui_row(report, true)
        .detail
        .as_deref()
        .map_or(0, |line| terminal_ui::text_width(line).div_ceil(width));
    detail_lines.saturating_add(1)
}

#[cfg(test)]
pub(crate) fn quota_watch_tui_max_scroll_offset_for_snapshot(
    snapshot: &AllQuotaWatchSnapshot,
    detail: bool,
    provider_filter: QuotaProviderFilter,
    sort: QuotaReportSort,
    max_lines: Option<usize>,
) -> usize {
    quota_watch_tui_max_scroll_offset_for_snapshot_with_width(
        snapshot,
        detail,
        provider_filter,
        sort,
        max_lines,
        120,
    )
}

pub(crate) fn quota_watch_tui_max_scroll_offset_for_snapshot_with_width(
    snapshot: &AllQuotaWatchSnapshot,
    detail: bool,
    provider_filter: QuotaProviderFilter,
    sort: QuotaReportSort,
    max_lines: Option<usize>,
    total_width: usize,
) -> usize {
    let AllQuotaWatchSnapshot::Reports { reports, .. } = snapshot else {
        return 0;
    };
    let filtered_reports = filter_quota_reports_by_provider(reports, provider_filter);
    if filtered_reports.is_empty() {
        return 0;
    }
    let sorted_indexes = sorted_quota_report_indexes_by(&filtered_reports, sort);
    quota_watch_tui_window_plan(
        &filtered_reports,
        &sorted_indexes,
        detail,
        max_lines,
        0,
        total_width,
    )
    .max_scroll
}

#[cfg(test)]
#[path = "span_presentation_tests.rs"]
mod span_presentation_tests;
