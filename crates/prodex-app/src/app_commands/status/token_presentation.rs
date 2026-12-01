use super::StatusOverview;
use prodex_mojo_core::{
    MojoError,
    info_render::{format_human_count, format_token_efficiency},
};
use ratatui::text::{Line, Span};
use terminal_ui::{tui_accent_style, tui_metric_style, tui_muted_style, tui_secondary_style};

pub(super) fn status_token_panel_lines(
    overview: Option<&StatusOverview>,
) -> Result<(Vec<Line<'static>>, String), MojoError> {
    let Some(overview) = overview else {
        return Ok((vec![Line::raw("loading token history…")], String::new()));
    };
    let summary = &overview.token_summary;
    let tokens = summary.total;
    let total = tokens.input_tokens.saturating_add(tokens.output_tokens);
    let lines = vec![
        Line::from(vec![
            Span::styled("total ", tui_secondary_style()),
            Span::styled(format_human_count(total)?, tui_metric_style()),
            Span::styled(
                format!(
                    "  {} event(s) / {} log(s)",
                    summary.event_count, summary.log_count
                ),
                tui_muted_style(),
            ),
        ]),
        Line::raw(format!(
            "in {}  cached {}  out {}  reasoning {}",
            format_human_count(tokens.input_tokens)?,
            format_human_count(tokens.cached_input_tokens)?,
            format_human_count(tokens.output_tokens)?,
            format_human_count(tokens.reasoning_tokens)?,
        )),
        Line::from(vec![
            Span::styled("token efficiency ", tui_secondary_style()),
            Span::styled(
                format_token_efficiency(
                    tokens.input_tokens,
                    tokens.cached_input_tokens,
                    tokens.output_tokens,
                )?,
                tui_accent_style(),
            ),
        ]),
        Line::from(vec![
            Span::styled("active/config ", tui_secondary_style()),
            Span::styled(
                format!("{} / {}", overview.runtime_profile, overview.active_profile),
                tui_accent_style(),
            ),
            Span::styled(
                format!("  {} profile(s)", overview.profile_count),
                tui_muted_style(),
            ),
        ]),
    ];
    let history_title = match (&overview.token_first_at, &overview.token_last_at) {
        (Some(first), Some(last)) => format!(" recent events {first} → {last} "),
        _ => " no token events ".to_owned(),
    };
    Ok((lines, history_title))
}
