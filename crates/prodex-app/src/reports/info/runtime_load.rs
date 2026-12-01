//! Runtime-load parsing and summaries.

use anyhow::{Result, ensure};
use runtime_proxy_crate::parse_plain_log_envelope;

use super::{
    BTreeMap, InfoQuotaWindow, InfoRuntimeLoadSummary, InfoRuntimeQuotaObservation,
    InfoRunwayEstimate,
};

pub fn collect_info_runtime_load_summary_from_texts<I, S>(
    log_count: usize,
    texts: I,
    now: i64,
    recent_window_seconds: i64,
    lookback_seconds: i64,
) -> InfoRuntimeLoadSummary
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let recent_cutoff = now.saturating_sub(recent_window_seconds);
    let lookback_cutoff = now.saturating_sub(lookback_seconds);
    let mut summary = InfoRuntimeLoadSummary {
        log_count,
        ..InfoRuntimeLoadSummary::default()
    };
    for text in texts {
        let mut latest_inflight_counts = BTreeMap::new();
        for line in text.as_ref().lines() {
            if let Some((profile, units)) = info_runtime_inflight_from_line(line) {
                latest_inflight_counts.insert(profile, units);
            }
            let Some(observation) = info_runtime_selection_observation_from_line(line) else {
                continue;
            };
            let timestamp = observation.timestamp;
            if timestamp >= recent_cutoff {
                summary.recent_selection_events += 1;
                summary.recent_first_timestamp = Some(
                    summary
                        .recent_first_timestamp
                        .map_or(timestamp, |first| first.min(timestamp)),
                );
                summary.recent_last_timestamp = Some(
                    summary
                        .recent_last_timestamp
                        .map_or(timestamp, |last| last.max(timestamp)),
                );
            }
            if timestamp >= lookback_cutoff {
                summary.observations.push(observation);
            }
        }
        // The report accumulates its unsigned counter with wrapping arithmetic.
        summary.active_inflight_units = latest_inflight_counts
            .into_values()
            .fold(summary.active_inflight_units, usize::wrapping_add);
    }
    summary.observations.sort_by(|left, right| {
        left.timestamp
            .cmp(&right.timestamp)
            .then_with(|| left.profile.cmp(&right.profile))
    });
    summary
}

pub fn info_runtime_selection_observation_from_line(
    line: &str,
) -> Option<InfoRuntimeQuotaObservation> {
    if !line.contains("selection_pick") && !line.contains("selection_keep_current") {
        return None;
    }
    let timestamp = runtime_log_timestamp_epoch(line)?;
    let fields = info_runtime_parse_fields(line);
    let profile = fields.get("profile")?;
    if profile == "none" {
        return None;
    }
    Some(InfoRuntimeQuotaObservation {
        timestamp,
        profile: profile.clone(),
        five_hour_remaining: fields.get("five_hour_remaining")?.parse::<i64>().ok()?,
        weekly_remaining: fields.get("weekly_remaining")?.parse::<i64>().ok()?,
    })
}

pub fn info_runtime_inflight_from_line(line: &str) -> Option<(String, usize)> {
    if !line.contains("profile_inflight ") {
        return None;
    }
    let fields = info_runtime_parse_fields(line);
    Some((
        fields.get("profile")?.clone(),
        fields.get("count")?.parse::<usize>().ok()?,
    ))
}

pub fn runtime_log_timestamp_epoch(line: &str) -> Option<i64> {
    let timestamp = info_runtime_line_timestamp(line)?;
    chrono::DateTime::parse_from_str(&timestamp, "%Y-%m-%d %H:%M:%S%.f %:z")
        .or_else(|_| chrono::DateTime::parse_from_str(&timestamp, "%Y-%m-%d %H:%M:%S %:z"))
        .ok()
        .map(|datetime| datetime.timestamp())
}

pub fn info_runtime_line_timestamp(line: &str) -> Option<String> {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(line) {
        return value
            .get("timestamp")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
    }
    parse_plain_log_envelope(line).timestamp.map(str::to_string)
}

pub fn info_runtime_parse_fields(line: &str) -> BTreeMap<String, String> {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(line)
        && let Some(fields) = value.get("fields").and_then(serde_json::Value::as_object)
    {
        return fields
            .iter()
            .filter_map(|(key, value)| {
                info_runtime_json_field_value(value).map(|value| (key.clone(), value))
            })
            .collect();
    }
    runtime_proxy_crate::runtime_proxy_log_fields(info_runtime_log_message(line))
}

pub(crate) fn info_runtime_log_message(line: &str) -> &str {
    parse_plain_log_envelope(line).message.trim()
}

fn info_runtime_json_field_value(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(value) => Some(value.clone()),
        serde_json::Value::Number(value) => Some(value.to_string()),
        serde_json::Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

pub fn estimate_info_runway(
    observations: &[InfoRuntimeQuotaObservation],
    window: InfoQuotaWindow,
    current_remaining: i64,
    now: i64,
    min_span_seconds: i64,
) -> Result<Option<InfoRunwayEstimate>> {
    const MAX_RUNWAY_OBSERVATIONS: usize = 4096;
    const MAX_PROFILE_BYTES: usize = 65_536;
    ensure!(
        min_span_seconds >= 0,
        "invalid quota runway observation span"
    );
    ensure!(
        observations.len() <= MAX_RUNWAY_OBSERVATIONS,
        "too many quota runway observations"
    );
    ensure!(
        observations
            .iter()
            .all(|observation| observation.profile.len() <= MAX_PROFILE_BYTES),
        "quota runway profile name exceeds {MAX_PROFILE_BYTES} bytes"
    );
    if current_remaining <= 0 {
        return Ok(Some(InfoRunwayEstimate {
            burn_per_hour: 0.0,
            observed_profiles: 0,
            observed_span_seconds: 0,
            exhaust_at: now,
        }));
    }

    let remaining = |observation: &InfoRuntimeQuotaObservation| match window {
        InfoQuotaWindow::FiveHour => observation.five_hour_remaining,
        InfoQuotaWindow::Weekly => observation.weekly_remaining,
    };
    let mut ordered = observations.iter().collect::<Vec<_>>();
    // Equal timestamps retain input order, including observations made across a quota reset.
    ordered.sort_by(|left, right| {
        left.profile
            .cmp(&right.profile)
            .then(left.timestamp.cmp(&right.timestamp))
    });
    let mut burn_per_hour = 0.0;
    let mut observed_profiles = 0;
    let mut earliest_timestamp = i64::MAX;
    let mut latest_timestamp = i64::MIN;
    for group in ordered.chunk_by(|left, right| left.profile == right.profile) {
        let [prior @ .., latest] = group else {
            continue;
        };
        let latest_remaining = remaining(latest);
        let mut earliest = *latest;
        let mut earliest_remaining = latest_remaining;
        // Stop at the most recent reset. Older windows do not contribute to the rate.
        for &observation in prior.iter().rev() {
            let candidate = remaining(observation);
            if candidate < earliest_remaining {
                break;
            }
            earliest = observation;
            earliest_remaining = candidate;
        }
        let burned = earliest_remaining.saturating_sub(latest_remaining);
        let span_seconds = latest.timestamp.saturating_sub(earliest.timestamp);
        if burned > 0 && span_seconds >= min_span_seconds {
            burn_per_hour += burned as f64 * 3600.0 / span_seconds as f64;
            observed_profiles += 1;
            earliest_timestamp = earliest_timestamp.min(earliest.timestamp);
            latest_timestamp = latest_timestamp.max(latest.timestamp);
        }
    }

    if observed_profiles == 0 {
        return Ok(None);
    }
    ensure!(burn_per_hour.is_finite(), "invalid quota runway burn rate");
    let seconds = (current_remaining as f64 / burn_per_hour * 3600.0).ceil() as i64;
    Ok(Some(InfoRunwayEstimate {
        burn_per_hour,
        observed_profiles,
        observed_span_seconds: latest_timestamp.saturating_sub(earliest_timestamp),
        exhaust_at: now.saturating_add(seconds),
    }))
}

#[cfg(test)]
#[path = "runtime_load_plan_tests.rs"]
mod plan_tests;
