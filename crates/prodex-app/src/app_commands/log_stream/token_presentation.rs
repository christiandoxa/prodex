use crate::app_commands::log_tui::format_output_tokens_per_second;
use crate::reports::InfoTokenUsageEvent;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use serde_json::{Map, Value};
use terminal_ui::{
    tui_accent_style, tui_metric_style, tui_muted_style, tui_primary_style, tui_tool_style,
};

pub(in crate::app_commands::log) fn token_log_json(
    event: &InfoTokenUsageEvent,
) -> serde_json::Result<String> {
    let mut value = serde_json::to_value(event)?;
    if let Some(rate) = value.get_mut("output_tokens_per_second") {
        // Preserve the rate's decimal spelling after the historical JSON envelope round trip.
        *rate = serde_json::from_str(&rate.to_string())?;
    }

    let mut fields = Map::new();
    if let Some(request) = event.request {
        fields.insert("request".to_string(), Value::String(request.to_string()));
    }
    for key in [
        "transport",
        "profile",
        "source",
        "input_tokens",
        "cached_input_tokens",
        "output_tokens",
        "reasoning_tokens",
        "generation_ms",
        "output_tokens_per_second",
    ] {
        if let Some(field) = value.get(key) {
            fields.insert(key.to_string(), field.clone());
        }
    }
    value["event"] = Value::String("token_usage".to_string());
    value["fields"] = Value::Object(fields);
    serde_json::to_string(&value)
}

pub(in crate::app_commands::log) fn token_log_metadata(
    event: &InfoTokenUsageEvent,
) -> Vec<(&'static str, String)> {
    token_context_fields(event)
        .into_iter()
        .chain(token_usage_fields(event))
        .chain([(
            "avg_output",
            format_output_tokens_per_second(token_average_rate(event)),
        )])
        .collect()
}

pub(in crate::app_commands::log) fn token_log_search_text(event: &InfoTokenUsageEvent) -> String {
    format!(
        "{} {} {} {} {} {} {} {} {}",
        event.timestamp,
        event
            .request
            .map(|value| value.to_string())
            .unwrap_or_default(),
        event.transport,
        event.profile,
        event.source,
        event.input_tokens,
        event.cached_input_tokens,
        event.output_tokens,
        event.reasoning_tokens,
    )
}

pub(in crate::app_commands::log) fn token_log_tui_lines(
    event: &InfoTokenUsageEvent,
) -> Vec<Line<'static>> {
    let [input, cache, output, reasoning, generation] = token_usage_fields(event);
    let mut rows = vec![
        Line::from(vec![
            Span::styled(event.timestamp.clone(), tui_muted_style()),
            Span::raw(" "),
            Span::styled(
                "TOKENS",
                Style::default()
                    .fg(Color::LightMagenta)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        token_fields_line(token_context_fields(event).map(|field| (field, tui_primary_style()))),
        token_fields_line([
            (input, tui_metric_style()),
            (cache, tui_accent_style()),
            (output, tui_metric_style()),
            (reasoning, tui_tool_style()),
            (generation, tui_metric_style()),
        ]),
    ];
    if let Some(rate) = token_average_rate(event) {
        rows.push(Line::from(vec![
            Span::styled("average ", tui_muted_style()),
            Span::styled(
                format_output_tokens_per_second(Some(rate)),
                tui_metric_style(),
            ),
        ]));
    }
    rows
}

fn token_context_fields(event: &InfoTokenUsageEvent) -> [(&'static str, String); 4] {
    [
        ("profile", event.profile.clone()),
        (
            "request",
            event
                .request
                .map(|request| request.to_string())
                .unwrap_or_else(|| "-".to_string()),
        ),
        ("transport", event.transport.clone()),
        ("source", event.source.clone()),
    ]
}

fn token_usage_fields(event: &InfoTokenUsageEvent) -> [(&'static str, String); 5] {
    [
        ("input", event.input_tokens.to_string()),
        ("cache", event.cached_input_tokens.to_string()),
        ("output", event.output_tokens.to_string()),
        ("reasoning", event.reasoning_tokens.to_string()),
        (
            "generation",
            event
                .generation_ms
                .map(|duration| format!("{duration}ms"))
                .unwrap_or_else(|| "unavailable".to_string()),
        ),
    ]
}

fn token_average_rate(event: &InfoTokenUsageEvent) -> Option<f64> {
    event
        .generation_ms
        .filter(|duration| *duration > 0)
        .and(event.output_tokens_per_second)
}

fn token_fields_line<const N: usize>(fields: [((&str, String), Style); N]) -> Line<'static> {
    let mut spans = Vec::with_capacity(N * 2);
    for ((label, value), style) in fields {
        let label = if spans.is_empty() {
            format!("{label} ")
        } else {
            format!(" {label} ")
        };
        spans.push(Span::styled(label, tui_muted_style()));
        spans.push(Span::styled(value, style));
    }
    Line::from(spans)
}
