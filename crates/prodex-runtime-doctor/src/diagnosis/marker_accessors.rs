use super::*;
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub fn runtime_doctor_marker_count(
    summary: &RuntimeDoctorSummary,
    marker: impl AsRef<str>,
) -> usize {
    let marker = marker.as_ref();
    summary.marker_counts.get(marker).copied().unwrap_or(0)
}

pub(super) fn runtime_doctor_facet_count(
    summary: &RuntimeDoctorSummary,
    facet: &str,
    value: &str,
) -> usize {
    summary
        .facet_counts
        .get(facet)
        .and_then(|counts| counts.get(value))
        .copied()
        .unwrap_or(0)
}

pub(crate) fn runtime_doctor_marker_last_field<'a>(
    summary: &'a RuntimeDoctorSummary,
    marker: impl AsRef<str>,
    field: &str,
) -> Option<&'a str> {
    let marker = marker.as_ref();
    summary
        .marker_last_fields
        .get(marker)
        .and_then(|fields| fields.get(field))
        .map(String::as_str)
}

pub(super) fn runtime_doctor_marker_last_usize_field(
    summary: &RuntimeDoctorSummary,
    marker: impl AsRef<str>,
    field: &str,
) -> Option<usize> {
    let fields = summary.marker_last_fields.get(marker.as_ref())?;
    crate::log_fields::runtime_doctor_parse_usize_field(fields, field)
}

pub(super) fn runtime_doctor_marker_scope(
    summary: &RuntimeDoctorSummary,
    marker: impl AsRef<str>,
    profile_field: &str,
    route_field: &str,
) -> Option<String> {
    let marker = marker.as_ref();
    let profile = runtime_doctor_marker_last_field(summary, marker, profile_field);
    let route = runtime_doctor_marker_last_field(summary, marker, route_field);
    match (profile, route) {
        (Some(profile), Some(route)) => Some(format!("{profile}/{route}")),
        (Some(value), None) | (None, Some(value)) => Some(value.to_owned()),
        (None, None) => None,
    }
}

pub fn runtime_doctor_count_breakdown(counts: &BTreeMap<String, usize>) -> String {
    if counts.is_empty() {
        return "-".to_owned();
    }
    let mut breakdown = String::new();
    for (index, (label, count)) in counts.iter().enumerate() {
        if index != 0 {
            breakdown.push_str(", ");
        }
        write!(breakdown, "{label}={count}").expect("writing to a String cannot fail");
    }
    breakdown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_marker_values_preserve_unsigned_decimal_rules() {
        let mut summary = RuntimeDoctorSummary::default();
        assert_eq!(
            runtime_doctor_marker_last_usize_field(&summary, "queued", "backlog"),
            None,
        );
        for (input, expected) in [
            ("+00017", Some(17)),
            ("0", Some(0)),
            (" 7", None),
            ("-1", None),
            ("18446744073709551616", None),
        ] {
            summary.marker_last_fields.insert(
                "queued".to_string(),
                BTreeMap::from([("backlog".to_string(), input.to_string())]),
            );
            assert_eq!(
                runtime_doctor_marker_last_usize_field(&summary, "queued", "backlog"),
                expected,
                "{input}",
            );
        }
    }

    #[test]
    fn marker_scope_preserves_presence_and_unicode() {
        let mut summary = RuntimeDoctorSummary::default();
        for (profile, route, expected) in [
            (None, None, None),
            (Some(""), None, Some("")),
            (None, Some(""), Some("")),
            (Some("🧭"), None, Some("🧭")),
            (None, Some("responses"), Some("responses")),
            (Some("東京"), Some("compact"), Some("東京/compact")),
            (Some(""), Some(""), Some("/")),
        ] {
            let fields = [("profile", profile), ("route", route)]
                .into_iter()
                .filter_map(|(key, value)| Some((key.to_owned(), value?.to_owned())))
                .collect();
            summary
                .marker_last_fields
                .insert("profile_health".to_owned(), fields);
            assert_eq!(
                runtime_doctor_marker_scope(&summary, "profile_health", "profile", "route")
                    .as_deref(),
                expected,
            );
        }
    }

    #[test]
    fn count_breakdown_preserves_order_zero_maximum_and_empty_output() {
        assert_eq!(runtime_doctor_count_breakdown(&BTreeMap::new()), "-");
        let counts = BTreeMap::from([("alpha".to_string(), 0), ("🧭".to_string(), usize::MAX)]);
        assert_eq!(
            runtime_doctor_count_breakdown(&counts),
            format!("alpha=0, 🧭={}", usize::MAX),
        );
    }

    #[test]
    fn count_breakdown_keeps_every_route_in_large_reports() {
        let counts = (0..=65_536)
            .map(|index| (format!("route-{index:05}"), index))
            .collect();
        let output = runtime_doctor_count_breakdown(&counts);
        let mut entries = output.split(", ");
        for index in 0..=65_536 {
            assert_eq!(
                entries.next(),
                Some(format!("route-{index:05}={index}").as_str())
            );
        }
        assert_eq!(entries.next(), None);
    }
}
