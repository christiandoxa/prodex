use super::{SessionReport, tui_hint_style, tui_primary_style, tui_secondary_style};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::ListItem;

enum SessionTuiMode {
    Inline,
    Scroll,
}

pub(super) fn session_scroll_lines(reports: &[SessionReport]) -> Vec<Line<'_>> {
    reports
        .iter()
        .flat_map(|report| session_tui_report_lines(report, SessionTuiMode::Scroll))
        .collect()
}

pub(super) fn session_report_tui_item(report: &SessionReport) -> ListItem<'_> {
    ListItem::new(Text::from(session_tui_report_lines(
        report,
        SessionTuiMode::Inline,
    )))
}

fn session_tui_report_lines(report: &SessionReport, mode: SessionTuiMode) -> Vec<Line<'_>> {
    let title = report
        .thread_name
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("Untitled session");
    let cwd = report.cwd.as_deref();
    let (profile_label, provider_label, cwd) = match mode {
        SessionTuiMode::Inline => (" profile ", " provider ", Some(cwd.unwrap_or("-"))),
        SessionTuiMode::Scroll => ("  profile ", "  provider ", cwd),
    };
    let secondary = tui_secondary_style();
    let mut lines = vec![
        Line::from(vec![
            Span::styled(
                report.id.as_str(),
                tui_hint_style().add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(title, tui_primary_style()),
        ]),
        Line::from(vec![
            Span::styled("updated ", secondary),
            Span::raw(report.updated_at.as_deref().unwrap_or("-")),
            Span::styled(profile_label, secondary),
            Span::raw(report.profile.as_deref().unwrap_or("-")),
            Span::styled(provider_label, secondary),
            Span::raw(report.model_provider.as_deref().unwrap_or("-")),
        ]),
    ];
    if let Some(cwd) = cwd {
        lines.push(Line::from(vec![
            Span::styled("cwd ", secondary),
            Span::raw(cwd),
        ]));
    }
    lines.push(Line::default());
    lines
}
