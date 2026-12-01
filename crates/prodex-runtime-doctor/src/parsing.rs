use anyhow::{Context, Result};
#[cfg(feature = "runtime-log-mojo")]
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[cfg(feature = "runtime-log-mojo")]
use super::*;

mod log_line;
#[cfg(feature = "runtime-log-mojo")]
mod request_timeline;
#[cfg(feature = "runtime-log-mojo")]
mod route_profile;
#[cfg(feature = "runtime-log-mojo")]
mod selection;

pub(crate) use log_line::RuntimeDoctorParsedLogLine;
#[cfg(all(test, feature = "runtime-log-mojo"))]
use log_line::runtime_doctor_parse_message_fields;
#[cfg(feature = "runtime-log-mojo")]
use log_line::{runtime_doctor_chain_event_summary, runtime_doctor_truncate_line};
#[cfg(feature = "runtime-log-mojo")]
use request_timeline::{
    RuntimeDoctorRequestTimelineBuilder, runtime_doctor_record_request_timeline_event,
    runtime_doctor_set_latest_request_timeline,
};
#[cfg(feature = "runtime-log-mojo")]
use route_profile::runtime_doctor_record_route_profile_event;
#[cfg(feature = "runtime-log-mojo")]
use selection::runtime_doctor_record_selection_summary;

#[cfg(feature = "runtime-log-mojo")]
fn runtime_doctor_marker_context_summary(
    context: BTreeMap<String, RuntimeDoctorMarkerContextSummary>,
) -> Vec<RuntimeDoctorMarkerContextSummary> {
    let mut entries = context
        .into_values()
        .filter(|entry| {
            !entry.routes.is_empty() || !entry.lanes.is_empty() || !entry.profiles.is_empty()
        })
        .collect::<Vec<_>>();
    entries.sort_by(|left, right| {
        right
            .total
            .cmp(&left.total)
            .then_with(|| left.marker.cmp(&right.marker))
    });
    entries
}

#[cfg(feature = "runtime-log-mojo")]
fn runtime_doctor_record_parsed_marker(
    summary: &mut RuntimeDoctorSummary,
    request_timelines: &mut BTreeMap<String, RuntimeDoctorRequestTimelineBuilder>,
    line: (usize, Option<&str>, &str),
    marker: &str,
    fields: &BTreeMap<String, String>,
) {
    let (line_index, line_timestamp, line) = line;
    *summary.marker_counts.entry(marker.to_string()).or_insert(0) += 1;
    summary.last_marker_line = Some(runtime_doctor_truncate_line(line));
    if matches!(
        marker,
        "chain_retried_owner" | "chain_dead_upstream_confirmed" | "stale_continuation"
    ) {
        summary.latest_chain_event = Some(runtime_doctor_chain_event_summary(marker, fields));
    }
    if !fields.is_empty() {
        summary
            .marker_last_fields
            .insert(marker.to_string(), fields.clone());
    }
    runtime_doctor_record_selection_summary(summary, marker, fields);
    runtime_doctor_record_route_profile_event(summary, line_timestamp, marker, fields);
    runtime_doctor_record_request_timeline_event(
        request_timelines,
        line_index,
        line_timestamp,
        marker,
        fields,
    );
}

#[cfg(feature = "runtime-log-mojo")]
fn increment_field_count(counts: &mut BTreeMap<String, usize>, value: &str) {
    if let Some(count) = counts.get_mut(value) {
        *count = count.saturating_add(1);
    } else {
        counts.insert(value.to_owned(), 1);
    }
}

#[cfg(feature = "runtime-log-mojo")]
fn runtime_doctor_count_marker_fields(
    summary: &mut RuntimeDoctorSummary,
    context: &mut BTreeMap<String, RuntimeDoctorMarkerContextSummary>,
    marker: &str,
    fields: &BTreeMap<String, String>,
) {
    const MAX_AGGREGATED_FIELD_BYTES: usize = 4 * 1024 * 1024;
    let field = |key: &str| {
        fields
            .get(key)
            .map(String::as_str)
            .filter(|value| value.len() <= MAX_AGGREGATED_FIELD_BYTES)
    };

    let entry =
        context
            .entry(marker.to_owned())
            .or_insert_with(|| RuntimeDoctorMarkerContextSummary {
                marker: marker.to_owned(),
                ..Default::default()
            });
    entry.total = entry.total.saturating_add(1);
    for (key, counts) in [
        ("route", &mut entry.routes),
        ("lane", &mut entry.lanes),
        ("profile", &mut entry.profiles),
    ] {
        if let Some(value) = field(key).filter(|value| !matches!(*value, "" | "-")) {
            increment_field_count(counts, value);
        }
    }

    if let Some(reason) = field("reason") {
        match marker {
            "chain_retried_owner" => {
                increment_field_count(&mut summary.chain_retried_owner_by_reason, reason);
            }
            "chain_dead_upstream_confirmed" => {
                increment_field_count(&mut summary.chain_dead_upstream_confirmed_by_reason, reason);
            }
            "stale_continuation" => {
                increment_field_count(&mut summary.stale_continuation_by_reason, reason);
                summary.latest_stale_continuation_reason = Some(reason.to_owned());
            }
            _ => {}
        }
    }

    match marker {
        "previous_response_not_found" => {
            if let Some(route) = field("route") {
                increment_field_count(&mut summary.previous_response_not_found_by_route, route);
            }
            if let Some(transport) = field("transport") {
                increment_field_count(
                    &mut summary.previous_response_not_found_by_transport,
                    transport,
                );
            }
        }
        "previous_response_fresh_fallback_blocked" => {
            if let Some(shape) = field("request_shape") {
                increment_field_count(
                    &mut summary.previous_response_fresh_fallback_blocked_by_request_shape,
                    shape,
                );
            }
        }
        _ => {}
    }

    for &facet in RUNTIME_DOCTOR_FACETS {
        if let Some(value) = field(facet) {
            let counts = summary.facet_counts.entry(facet.to_owned()).or_default();
            increment_field_count(counts, value);
        }
    }
}

pub fn read_runtime_log_tail(path: &Path, max_bytes: usize) -> Result<Vec<u8>> {
    let mut file =
        fs::File::open(path).with_context(|| format!("failed to open {}", path.display()))?;
    let len = file
        .metadata()
        .with_context(|| format!("failed to inspect {}", path.display()))?
        .len();
    let start = len.saturating_sub(max_bytes as u64);
    file.seek(SeekFrom::Start(start))
        .with_context(|| format!("failed to seek {}", path.display()))?;
    let mut buffer = Vec::new();
    file.read_to_end(&mut buffer)
        .with_context(|| format!("failed to read {}", path.display()))?;
    let drop_first = runtime_proxy_crate::log_tail_boundary(&buffer, start > 0);
    buffer.drain(..drop_first);
    Ok(buffer)
}

#[cfg(feature = "runtime-log-mojo")]
pub fn summarize_runtime_log_tail(tail: &[u8]) -> RuntimeDoctorSummary {
    let text = String::from_utf8_lossy(tail);
    let mut summary = RuntimeDoctorSummary::default();
    let mut request_timelines: BTreeMap<String, RuntimeDoctorRequestTimelineBuilder> =
        BTreeMap::new();
    let mut marker_context: BTreeMap<String, RuntimeDoctorMarkerContextSummary> = BTreeMap::new();
    for (line_index, line) in text.lines().enumerate() {
        let parsed_line = RuntimeDoctorParsedLogLine::new(line);
        summary.line_count += 1;
        let line_timestamp = parsed_line.timestamp();
        if let Some(timestamp) = line_timestamp.clone() {
            if summary.first_timestamp.is_none() {
                summary.first_timestamp = Some(timestamp.clone());
            }
            summary.last_timestamp = Some(timestamp);
        }
        if let Some(marker) = parsed_line.marker_name() {
            let fields = parsed_line.fields();
            runtime_doctor_record_parsed_marker(
                &mut summary,
                &mut request_timelines,
                (line_index, line_timestamp.as_deref(), line),
                &marker,
                &fields,
            );
            runtime_doctor_count_marker_fields(&mut summary, &mut marker_context, &marker, &fields);
        }
    }
    summary.marker_context_summary = runtime_doctor_marker_context_summary(marker_context);
    runtime_doctor_set_latest_request_timeline(&mut summary, request_timelines);
    diagnosis::runtime_doctor_finalize_log_summary(&mut summary);
    summary
}

#[cfg(all(test, feature = "runtime-log-mojo"))]
#[path = "../tests/src/parsing.rs"]
mod tests;

#[cfg(test)]
mod log_tail_reader_tests {
    use super::read_runtime_log_tail;

    #[test]
    fn log_tail_boundary_keeps_only_complete_lines_after_middle_seek() {
        let path = std::env::temp_dir().join(format!(
            "prodex-runtime-doctor-tail-test-{}.log",
            std::process::id(),
        ));
        let body = b"first\nsecond\nthird\n";
        std::fs::write(&path, body).unwrap();
        assert_eq!(read_runtime_log_tail(&path, 1024).unwrap(), body);
        assert_eq!(read_runtime_log_tail(&path, 10).unwrap(), b"third\n");
        assert_eq!(read_runtime_log_tail(&path, 4).unwrap(), b"");
        assert_eq!(read_runtime_log_tail(&path, 0).unwrap(), b"");
        std::fs::write(&path, b"unterminated").unwrap();
        assert_eq!(read_runtime_log_tail(&path, 4).unwrap(), b"ated");
        std::fs::write(&path, b"\xff\xfe\n{\"event\":\"\xe9\x9b\xaa\"}\n").unwrap();
        assert_eq!(
            read_runtime_log_tail(&path, 17).unwrap(),
            "{\"event\":\"雪\"}\n".as_bytes()
        );
        std::fs::remove_file(&path).unwrap();
    }
}
