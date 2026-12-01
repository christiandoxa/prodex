use std::collections::BTreeMap;

use crate::{RuntimeDoctorProfileSummary, RuntimeDoctorRouteSummary};

use super::quota::{
    runtime_doctor_quota_freshness_label, runtime_doctor_quota_pressure_band,
    runtime_doctor_quota_pressure_band_reason, runtime_doctor_quota_status_at,
    runtime_doctor_quota_window_status_reason,
};
use super::routes::{
    runtime_doctor_effective_score, runtime_doctor_route_bad_pairing_key,
    runtime_doctor_route_circuit_key, runtime_doctor_route_health_key,
    runtime_doctor_route_kind_label, runtime_doctor_route_performance_key,
    runtime_doctor_transport_backoff_key,
};
use super::{
    RuntimeDoctorBackoffMaps, RuntimeDoctorHealthScore, RuntimeDoctorQuotaWindowStatus,
    RuntimeDoctorRouteKind, RuntimeDoctorStateSummaryConfig, RuntimeDoctorUsageSnapshot,
};

pub fn runtime_doctor_route_circuit_state(until: Option<i64>, now: i64) -> &'static str {
    match until.filter(|until| *until >= 0) {
        Some(until) if until > now => "open",
        Some(_) => "half_open",
        None => "closed",
    }
}

pub fn runtime_doctor_profile_summaries(
    profile_names: &[String],
    usage_snapshots: &BTreeMap<String, RuntimeDoctorUsageSnapshot>,
    scores: &BTreeMap<String, RuntimeDoctorHealthScore>,
    backoffs: RuntimeDoctorBackoffMaps<'_>,
    now: i64,
    config: RuntimeDoctorStateSummaryConfig,
) -> Vec<RuntimeDoctorProfileSummary> {
    let route_kinds = [
        RuntimeDoctorRouteKind::Responses,
        RuntimeDoctorRouteKind::Websocket,
        RuntimeDoctorRouteKind::Compact,
        RuntimeDoctorRouteKind::Standard,
    ];
    profile_names
        .iter()
        .map(|profile_name| {
            let snapshot = usage_snapshots.get(profile_name);
            let unknown = RuntimeDoctorQuotaWindowStatus::Unknown;
            let (five_hour_status, weekly_status) = snapshot.map_or((unknown, unknown), |value| {
                (
                    runtime_doctor_quota_status_at(
                        value.five_hour_status,
                        value.five_hour_reset_at,
                        now,
                    ),
                    runtime_doctor_quota_status_at(value.weekly_status, value.weekly_reset_at, now),
                )
            });
            let quota_band = runtime_doctor_quota_pressure_band_reason(
                runtime_doctor_quota_pressure_band(five_hour_status)
                    .max(runtime_doctor_quota_pressure_band(weekly_status)),
            );
            let five_hour_status = runtime_doctor_quota_window_status_reason(five_hour_status);
            let weekly_status = runtime_doctor_quota_window_status_reason(weekly_status);
            let profile_backoff = backoffs.transport_backoff_until.get(profile_name).copied();
            let routes = route_kinds
                .into_iter()
                .map(|route_kind| {
                    let circuit_until = backoffs
                        .route_circuit_open_until
                        .get(&runtime_doctor_route_circuit_key(profile_name, route_kind))
                        .copied();
                    let route_backoff = backoffs
                        .transport_backoff_until
                        .get(&runtime_doctor_transport_backoff_key(
                            profile_name,
                            route_kind,
                        ))
                        .copied();
                    let transport_backoff_until = route_backoff
                        .into_iter()
                        .chain(profile_backoff)
                        .filter(|&until| until > now)
                        .max();
                    let health_score = scores
                        .get(&runtime_doctor_route_health_key(profile_name, route_kind))
                        .map_or(0, |entry| {
                            runtime_doctor_effective_score(entry, now, config.health_decay_seconds)
                        });
                    let bad_pairing_score = scores
                        .get(&runtime_doctor_route_bad_pairing_key(
                            profile_name,
                            route_kind,
                        ))
                        .map_or(0, |entry| {
                            runtime_doctor_effective_score(
                                entry,
                                now,
                                config.bad_pairing_decay_seconds,
                            )
                        });
                    let performance_score = scores
                        .get(&runtime_doctor_route_performance_key(
                            profile_name,
                            route_kind,
                        ))
                        .map_or(0, |entry| {
                            runtime_doctor_effective_score(
                                entry,
                                now,
                                config.performance_decay_seconds,
                            )
                        });
                    RuntimeDoctorRouteSummary {
                        route: runtime_doctor_route_kind_label(route_kind).to_owned(),
                        circuit_state: runtime_doctor_route_circuit_state(circuit_until, now)
                            .to_owned(),
                        circuit_until,
                        transport_backoff_until,
                        health_score,
                        bad_pairing_score,
                        performance_score,
                        quota_band: quota_band.to_owned(),
                        five_hour_status: five_hour_status.to_owned(),
                        weekly_status: weekly_status.to_owned(),
                    }
                })
                .collect::<Vec<_>>();
            let transport_backoff_until = routes
                .iter()
                .filter_map(|route| route.transport_backoff_until)
                .max();
            RuntimeDoctorProfileSummary {
                profile: profile_name.clone(),
                quota_freshness: runtime_doctor_quota_freshness_label(
                    snapshot,
                    now,
                    config.usage_snapshot_stale_grace_seconds,
                )
                .to_owned(),
                quota_age_seconds: snapshot
                    .map_or(i64::MAX, |value| now.saturating_sub(value.checked_at)),
                retry_backoff_until: backoffs.retry_backoff_until.get(profile_name).copied(),
                transport_backoff_until,
                routes,
            }
        })
        .collect()
}
