//! Token-usage parsing and rendering.

use super::{
    InfoTokenUsageCounts, InfoTokenUsageEvent, InfoTokenUsageSummary, info_runtime_parse_fields,
};

pub fn collect_info_token_usage_summary_from_texts<I, S>(
    log_count: usize,
    texts: I,
) -> InfoTokenUsageSummary
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut summary = InfoTokenUsageSummary {
        log_count,
        ..InfoTokenUsageSummary::default()
    };
    for text in texts {
        for (profile, usage) in text.as_ref().lines().filter_map(info_token_usage_from_line) {
            summary.event_count += 1;
            add_token_usage_counts(&mut summary.total, usage);
            let profile = summary.by_profile.entry(profile).or_default();
            profile.event_count += 1;
            add_token_usage_counts(&mut profile.total, usage);
        }
    }
    summary
}

fn add_token_usage_counts(total: &mut InfoTokenUsageCounts, usage: InfoTokenUsageCounts) {
    total.input_tokens = total.input_tokens.saturating_add(usage.input_tokens);
    total.cached_input_tokens = total
        .cached_input_tokens
        .saturating_add(usage.cached_input_tokens);
    total.output_tokens = total.output_tokens.saturating_add(usage.output_tokens);
    total.reasoning_tokens = total
        .reasoning_tokens
        .saturating_add(usage.reasoning_tokens);
}

pub fn info_token_usage_from_line(line: &str) -> Option<(String, InfoTokenUsageCounts)> {
    let event = info_token_usage_event_from_line(line)?;
    Some((
        event.profile,
        InfoTokenUsageCounts {
            input_tokens: event.input_tokens,
            cached_input_tokens: event.cached_input_tokens,
            output_tokens: event.output_tokens,
            reasoning_tokens: event.reasoning_tokens,
        },
    ))
}

pub fn info_token_usage_event_from_line(line: &str) -> Option<InfoTokenUsageEvent> {
    info_token_usage_event_from_line_with_event(line, "token_usage")
}

pub fn info_token_usage_progress_event_from_line(line: &str) -> Option<InfoTokenUsageEvent> {
    info_token_usage_event_from_line_with_event(line, "token_usage_progress")
}

fn info_token_usage_event_from_line_with_event(
    line: &str,
    event_name: &str,
) -> Option<InfoTokenUsageEvent> {
    if !info_runtime_line_has_event(line, event_name) {
        return None;
    }
    let fields = info_runtime_parse_fields(line);
    let count = |key| fields.get(key).and_then(|value| value.parse::<u64>().ok());
    let progress = event_name == "token_usage_progress";
    let input_tokens = if progress {
        count("input_tokens").unwrap_or_default()
    } else {
        count("input_tokens")?
    };
    let output_tokens = match fields.get("output_tokens") {
        Some(value) => value.parse::<u64>().ok()?,
        None if progress => return None,
        None => 0,
    };
    let generation_ms = count("generation_ms").filter(|duration| {
        *duration > 0
            && fields.get("output_tokens_per_second").is_none_or(|value| {
                value
                    .parse::<f64>()
                    .is_ok_and(|rate| rate.is_finite() && rate > 0.0)
            })
    });
    let output_tokens_per_second =
        generation_ms.and_then(|duration| token_output_rate(output_tokens, duration));
    Some(InfoTokenUsageEvent {
        timestamp: info_token_usage_timestamp(line),
        request: count("request"),
        profile: fields
            .get("profile")
            .cloned()
            .unwrap_or_else(|| "unknown".to_string()),
        transport: fields
            .get("transport")
            .cloned()
            .unwrap_or_else(|| "unknown".to_string()),
        source: fields
            .get("source")
            .cloned()
            .unwrap_or_else(|| "unknown".to_string()),
        input_tokens,
        cached_input_tokens: count("cached_input_tokens").unwrap_or_default(),
        output_tokens,
        reasoning_tokens: count("reasoning_tokens").unwrap_or_default(),
        generation_ms,
        output_tokens_per_second,
    })
}

pub(crate) fn token_output_rate(output_tokens: u64, generation_ms: u64) -> Option<f64> {
    if output_tokens == 0 || generation_ms == 0 {
        return None;
    }
    Some(output_tokens as f64 * 1000.0 / generation_ms as f64)
}

fn info_runtime_line_has_event(line: &str, expected: &str) -> bool {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(line) {
        return value.get("event").and_then(serde_json::Value::as_str) == Some(expected);
    }
    runtime_proxy_crate::runtime_proxy_log_event(super::info_runtime_log_message(line))
        == Some(expected)
}

fn info_token_usage_timestamp(line: &str) -> String {
    if let Some(timestamp) = line
        .strip_prefix('[')
        .and_then(|line| line.split_once(']'))
        .map(|(timestamp, _)| timestamp)
    {
        return timestamp.to_string();
    }
    serde_json::from_str::<serde_json::Value>(line)
        .ok()
        .and_then(|value| value.get("timestamp")?.as_str().map(str::to_string))
        .unwrap_or_default()
}

pub fn format_info_token_usage_summary(summary: &InfoTokenUsageSummary) -> String {
    let by_profile =
        summary
            .by_profile
            .iter()
            .map(|(profile, data)| terminal_ui::TokenUsageProfileDisplay {
                profile,
                total: data.total,
            });

    terminal_ui::format_info_token_usage_summary_display(
        summary.event_count,
        summary.log_count,
        summary.total,
        by_profile,
    )
}

#[cfg(test)]
#[path = "token_usage_number_tests.rs"]
mod number_tests;

#[cfg(test)]
#[path = "token_usage_aggregate_tests.rs"]
mod aggregate_tests;
