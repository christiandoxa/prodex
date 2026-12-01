use super::*;
use std::{cmp::Reverse, collections::BTreeMap, str::FromStr};

fn runtime_doctor_route_marker_fields<'a>(
    summary: &'a RuntimeDoctorSummary,
    marker: &str,
    profile: &str,
    route: &str,
) -> Option<&'a BTreeMap<String, String>> {
    summary.marker_last_fields.get(marker).filter(|fields| {
        let matches = |key, expected| {
            fields
                .get(key)
                .is_none_or(|value| value.as_str() == "-" || value.as_str() == expected)
        };
        matches("profile", profile) && matches("route", route)
    })
}

fn parse_route_field<T: FromStr>(fields: &BTreeMap<String, String>, key: &str) -> Option<T> {
    fields.get(key)?.parse().ok()
}

fn runtime_doctor_apply_route_marker_fields(
    summary: &RuntimeDoctorSummary,
    entry: &mut RuntimeDoctorRouteHealthSummary,
) {
    if let Some(fields) =
        runtime_doctor_route_marker_fields(summary, "profile_health", &entry.profile, &entry.route)
    {
        entry.health_score = parse_route_field(fields, "score").or(entry.health_score);
        entry.health_reason = fields.get("reason").cloned();
    }
    if let Some(fields) = runtime_doctor_route_marker_fields(
        summary,
        "profile_bad_pairing",
        &entry.profile,
        &entry.route,
    ) {
        entry.bad_pairing_score = parse_route_field(fields, "score").or(entry.bad_pairing_score);
        entry.bad_pairing_reason = fields.get("reason").cloned();
    }
    if let Some(fields) =
        runtime_doctor_route_marker_fields(summary, "profile_latency", &entry.profile, &entry.route)
    {
        entry.latency_score = parse_route_field(fields, "score").or(entry.latency_score);
        entry.latency_reason = fields.get("reason").cloned();
    }
    if let Some(fields) = runtime_doctor_route_marker_fields(
        summary,
        "profile_circuit_open",
        &entry.profile,
        &entry.route,
    ) {
        entry.circuit_state = Some("open".to_string());
        entry.circuit_until = parse_route_field(fields, "until").or(entry.circuit_until);
        entry.circuit_reason = fields.get("reason").cloned();
    }
    if let Some(fields) = runtime_doctor_route_marker_fields(
        summary,
        "profile_transport_backoff",
        &entry.profile,
        &entry.route,
    ) {
        entry.transport_backoff_until =
            parse_route_field(fields, "until").or(entry.transport_backoff_until);
        entry.transport_backoff_context = fields
            .get("context")
            .or_else(|| fields.get("reason"))
            .cloned();
    }
}

pub(super) fn runtime_doctor_route_health(
    summary: &RuntimeDoctorSummary,
) -> Vec<RuntimeDoctorRouteHealthSummary> {
    let mut grouped = BTreeMap::<_, RuntimeDoctorRouteHealthSummary>::new();
    for event in &summary.route_profile_events {
        let profile = event.profile.as_deref().unwrap_or("unknown");
        let route = event.route.as_deref().unwrap_or("unknown");
        let entry = grouped.entry((profile, route)).or_default();
        entry.event_count += 1;
        entry.latest_timestamp.clone_from(&event.timestamp);
        entry.latest_marker = Some(event.marker.clone());
        if let Some(reason) = event.detail.split_whitespace().find_map(|token| {
            token
                .strip_prefix("reason=")
                .or_else(|| token.strip_prefix("outcome="))
        }) {
            entry.latest_reason = Some(reason.to_owned());
        }
    }
    for profile in &summary.profiles {
        for route in &profile.routes {
            let entry = grouped
                .entry((profile.profile.as_str(), route.route.as_str()))
                .or_default();
            entry.health_score = Some(route.health_score);
            entry.bad_pairing_score = Some(route.bad_pairing_score);
            entry.latency_score = Some(route.performance_score);
            entry.circuit_state = Some(route.circuit_state.clone());
            entry.circuit_until = route.circuit_until;
            entry.transport_backoff_until = route.transport_backoff_until;
        }
    }

    let mut routes = grouped
        .into_iter()
        .map(|((profile, route), mut entry)| {
            entry.profile = profile.to_owned();
            entry.route = route.to_owned();
            runtime_doctor_apply_route_marker_fields(summary, &mut entry);
            entry
        })
        .collect::<Vec<_>>();
    // Stable sorting keeps the map's profile and route order for tied counts.
    routes.sort_by_key(|entry| Reverse(entry.event_count));
    routes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_marker_fields_honor_wildcards_and_checked_integer_boundaries() {
        let mut summary = RuntimeDoctorSummary::default();
        summary.marker_last_fields.insert(
            "profile_health".into(),
            BTreeMap::from([
                ("profile".into(), "-".into()),
                ("route".into(), "-".into()),
                ("score".into(), "+4294967295".into()),
                ("reason".into(), "📈".into()),
            ]),
        );
        summary.marker_last_fields.insert(
            "profile_circuit_open".into(),
            BTreeMap::from([
                ("profile".into(), "東京".into()),
                ("route".into(), "responses".into()),
                ("until".into(), i64::MIN.to_string()),
            ]),
        );
        summary.marker_last_fields.insert(
            "profile_transport_backoff".into(),
            BTreeMap::from([
                ("profile".into(), "beta".into()),
                ("until".into(), "9223372036854775808".into()),
            ]),
        );
        let mut entry = RuntimeDoctorRouteHealthSummary {
            profile: "東京".into(),
            route: "responses".into(),
            health_score: Some(7),
            transport_backoff_until: Some(15),
            ..RuntimeDoctorRouteHealthSummary::default()
        };
        runtime_doctor_apply_route_marker_fields(&summary, &mut entry);
        assert_eq!(entry.health_score, Some(u32::MAX));
        assert_eq!(entry.health_reason.as_deref(), Some("📈"));
        assert_eq!(entry.circuit_state.as_deref(), Some("open"));
        assert_eq!(entry.circuit_until, Some(i64::MIN));
        assert_eq!(entry.transport_backoff_until, Some(15));

        let mut unmatched = RuntimeDoctorRouteHealthSummary {
            profile: "alpha".into(),
            route: "websocket".into(),
            health_score: Some(2),
            ..RuntimeDoctorRouteHealthSummary::default()
        };
        runtime_doctor_apply_route_marker_fields(&summary, &mut unmatched);
        assert_eq!(unmatched.health_score, Some(u32::MAX));
        assert_eq!(unmatched.circuit_state, None);
    }
    #[test]
    fn route_health_keeps_latest_events_reasons_and_state_per_route() {
        let event =
            |profile: &str, marker: &str, detail: &str| crate::RuntimeDoctorRouteProfileEvent {
                profile: Some(profile.into()),
                route: Some("responses".into()),
                marker: marker.into(),
                detail: detail.into(),
                ..Default::default()
            };
        let snapshot = |profile: &str, score| crate::RuntimeDoctorProfileSummary {
            profile: profile.into(),
            routes: vec![crate::RuntimeDoctorRouteSummary {
                route: "responses".into(),
                health_score: score,
                ..Default::default()
            }],
            ..Default::default()
        };
        let summary = RuntimeDoctorSummary {
            route_profile_events: vec![
                event(
                    "beta",
                    "first",
                    "state=open\u{85}outcome=prior reason=ignored",
                ),
                event("alpha", "first", "reason= outcome=ignored"),
                event("delta", "first", "reason=ready"),
                event("beta", "latest", "context=ready"),
            ],
            profiles: vec![
                snapshot("alpha", 2),
                snapshot("gamma", 7),
                snapshot("alpha", 9),
            ],
            ..Default::default()
        };
        let groups = runtime_doctor_route_health(&summary);
        assert_eq!(
            groups
                .iter()
                .map(|row| (row.profile.as_str(), row.event_count))
                .collect::<Vec<_>>(),
            [("beta", 2), ("alpha", 1), ("delta", 1), ("gamma", 0)]
        );
        assert_eq!(groups[0].latest_marker.as_deref(), Some("latest"));
        assert_eq!(groups[0].latest_reason.as_deref(), Some("prior"));
        assert_eq!(groups[1].latest_reason.as_deref(), Some(""));
        assert_eq!(groups[1].health_score, Some(9));
        assert_eq!(groups[3].latest_marker, None);
    }
}
