use super::StatusOverview;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use terminal_ui::{
    tui_accent_style, tui_error_style, tui_hint_style, tui_muted_style, tui_secondary_style,
    tui_title_style,
};

pub(super) fn status_header_line(
    overview: Option<&StatusOverview>,
    refreshing: bool,
) -> Line<'static> {
    let (profile, updated) = overview
        .map(|overview| {
            (
                overview.runtime_profile.as_str(),
                overview.updated_at.as_str(),
            )
        })
        .unwrap_or(("loading", "waiting for first snapshot"));
    let state = if refreshing { "refreshing" } else { "live" };
    Line::from(vec![
        Span::styled(" PRODEX STATUS ", tui_title_style()),
        Span::styled(format!(" profile {profile} "), tui_accent_style()),
        Span::styled(format!(" {state} · {updated} "), tui_secondary_style()),
    ])
}

pub(super) fn status_footer_line(error: Option<&str>) -> Line<'_> {
    if let Some(error) = error {
        return Line::from(vec![
            Span::styled(" refresh error: ", tui_error_style()),
            Span::styled(error, tui_muted_style()),
        ]);
    }
    let hint = tui_hint_style().add_modifier(Modifier::BOLD);
    Line::from(vec![
        Span::styled(" q/esc ", hint),
        Span::raw("quit  "),
        Span::styled("r ", hint),
        Span::raw("refresh  "),
        Span::styled(
            "NET shows Prodex socket queues; disk rates come from /proc/<pid>/io",
            tui_muted_style(),
        ),
    ])
}
