use std::collections::BTreeMap;

use super::{
    RuntimeDoctorBackoffMaps, RuntimeDoctorHealthScore, RuntimeDoctorRouteKind,
    RuntimeDoctorStateSummaryConfig,
};

pub fn runtime_doctor_route_kind_label(route_kind: RuntimeDoctorRouteKind) -> &'static str {
    match route_kind {
        RuntimeDoctorRouteKind::Responses => "responses",
        RuntimeDoctorRouteKind::Websocket => "websocket",
        RuntimeDoctorRouteKind::Compact => "compact",
        RuntimeDoctorRouteKind::Standard => "standard",
    }
}

#[cfg(feature = "state-summary-mojo")]
pub(super) fn runtime_doctor_route_health_key(
    profile_name: &str,
    route_kind: RuntimeDoctorRouteKind,
) -> String {
    format!(
        "__route_health__:{}:{profile_name}",
        runtime_doctor_route_kind_label(route_kind)
    )
}

#[cfg(feature = "state-summary-mojo")]
pub(super) fn runtime_doctor_route_bad_pairing_key(
    profile_name: &str,
    route_kind: RuntimeDoctorRouteKind,
) -> String {
    format!(
        "__route_bad_pairing__:{}:{profile_name}",
        runtime_doctor_route_kind_label(route_kind)
    )
}

#[cfg(feature = "state-summary-mojo")]
pub(super) fn runtime_doctor_route_performance_key(
    profile_name: &str,
    route_kind: RuntimeDoctorRouteKind,
) -> String {
    format!(
        "__route_performance__:{}:{profile_name}",
        runtime_doctor_route_kind_label(route_kind)
    )
}

#[cfg(feature = "state-summary-mojo")]
pub(super) fn runtime_doctor_route_circuit_key(
    profile_name: &str,
    route_kind: RuntimeDoctorRouteKind,
) -> String {
    format!(
        "__route_circuit__:{}:{profile_name}",
        runtime_doctor_route_kind_label(route_kind)
    )
}

#[cfg(feature = "state-summary-mojo")]
pub(super) fn runtime_doctor_transport_backoff_key(
    profile_name: &str,
    route_kind: RuntimeDoctorRouteKind,
) -> String {
    format!(
        "__route_transport_backoff__:{}:{profile_name}",
        runtime_doctor_route_kind_label(route_kind)
    )
}

const MAX_DEGRADED_ROUTES: usize = 8;
const MAX_ROUTE_KEY_BYTES: usize = 4 * 1024;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct DegradedRoute<'a> {
    profile: &'a str,
    route: &'a str,
    degradation: RouteDegradation,
}

// Variant order follows the report labels. Equal labels compare their numeric values.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum RouteDegradation {
    BadPairing(u32),
    Circuit(i64),
    Health(u32),
    RetryBackoff(i64),
    TransportBackoff(i64),
}

impl DegradedRoute<'_> {
    fn render(self, now: i64) -> String {
        let Self {
            profile,
            route,
            degradation,
        } = self;
        match degradation {
            RouteDegradation::BadPairing(score) => format!("{profile}/{route} bad_pairing={score}"),
            RouteDegradation::Circuit(until) => {
                let state = if until > now { "open" } else { "half-open" };
                format!("{profile}/{route} circuit={state} until={until}")
            }
            RouteDegradation::Health(score) => format!("{profile}/{route} health={score}"),
            RouteDegradation::RetryBackoff(until) => {
                format!("{profile}/{route} retry_backoff until={until}")
            }
            RouteDegradation::TransportBackoff(until) => {
                format!("{profile}/{route} transport_backoff until={until}")
            }
        }
    }
}

fn bounded_route_entries<T>(entries: &BTreeMap<String, T>) -> impl Iterator<Item = (&str, &T)> {
    entries
        .iter()
        .filter(|(key, _)| key.len() <= MAX_ROUTE_KEY_BYTES)
        .map(|(key, value)| (key.as_str(), value))
}

fn route_key_parts<'a>(key: &'a str, prefix: &str) -> Option<(&'a str, &'a str)> {
    let (route, profile) = key.strip_prefix(prefix)?.split_once(':')?;
    Some((profile, route))
}

fn insert_degraded_route<'a>(routes: &mut Vec<DegradedRoute<'a>>, route: DegradedRoute<'a>) {
    if let Err(index) = routes.binary_search(&route)
        && index < MAX_DEGRADED_ROUTES
    {
        if routes.len() == MAX_DEGRADED_ROUTES {
            routes.pop();
        }
        routes.insert(index, route);
    }
}

pub(super) fn runtime_doctor_effective_score(
    entry: &RuntimeDoctorHealthScore,
    now: i64,
    decay_seconds: i64,
) -> u32 {
    let elapsed = now.saturating_sub(entry.updated_at).max(0);
    let decay = elapsed / decay_seconds.max(1);
    u32::try_from(decay).map_or(0, |decay| entry.score.saturating_sub(decay))
}

#[cfg(test)]
pub(super) fn runtime_doctor_effective_health_score(
    entry: &RuntimeDoctorHealthScore,
    now: i64,
    config: RuntimeDoctorStateSummaryConfig,
) -> u32 {
    runtime_doctor_effective_score(entry, now, config.health_decay_seconds)
}

pub fn runtime_doctor_degraded_routes(
    backoffs: RuntimeDoctorBackoffMaps<'_>,
    scores: &BTreeMap<String, RuntimeDoctorHealthScore>,
    now: i64,
    config: RuntimeDoctorStateSummaryConfig,
) -> Vec<String> {
    let mut routes = Vec::with_capacity(MAX_DEGRADED_ROUTES);
    for (profile, &until) in bounded_route_entries(backoffs.retry_backoff_until) {
        insert_degraded_route(
            &mut routes,
            DegradedRoute {
                profile,
                route: "retry",
                degradation: RouteDegradation::RetryBackoff(until),
            },
        );
    }
    for (key, &until) in bounded_route_entries(backoffs.transport_backoff_until) {
        let (profile, route) =
            route_key_parts(key, "__route_transport_backoff__:").unwrap_or((key, "transport"));
        insert_degraded_route(
            &mut routes,
            DegradedRoute {
                profile,
                route,
                degradation: RouteDegradation::TransportBackoff(until),
            },
        );
    }
    for (key, &until) in bounded_route_entries(backoffs.route_circuit_open_until) {
        if let Some((profile, route)) = route_key_parts(key, "__route_circuit__:") {
            insert_degraded_route(
                &mut routes,
                DegradedRoute {
                    profile,
                    route,
                    degradation: RouteDegradation::Circuit(until),
                },
            );
        }
    }
    for (key, entry) in bounded_route_entries(scores) {
        let (profile, route, degradation) =
            if let Some((profile, route)) = route_key_parts(key, "__route_bad_pairing__:") {
                let score =
                    runtime_doctor_effective_score(entry, now, config.bad_pairing_decay_seconds);
                (profile, route, RouteDegradation::BadPairing(score))
            } else if let Some((profile, route)) = route_key_parts(key, "__route_health__:") {
                let score = runtime_doctor_effective_score(entry, now, config.health_decay_seconds);
                (profile, route, RouteDegradation::Health(score))
            } else {
                continue;
            };
        if !matches!(
            degradation,
            RouteDegradation::BadPairing(0) | RouteDegradation::Health(0)
        ) {
            insert_degraded_route(
                &mut routes,
                DegradedRoute {
                    profile,
                    route,
                    degradation,
                },
            );
        }
    }
    routes.into_iter().map(|route| route.render(now)).collect()
}
