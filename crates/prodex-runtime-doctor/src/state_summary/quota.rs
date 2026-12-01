use super::{RuntimeDoctorQuotaWindowStatus, RuntimeDoctorUsageSnapshot};

#[cfg(feature = "state-summary-mojo")]
use super::RuntimeDoctorQuotaPressureBand;

#[cfg(feature = "state-summary-mojo")]
pub(super) fn runtime_doctor_quota_pressure_band(
    status: RuntimeDoctorQuotaWindowStatus,
) -> RuntimeDoctorQuotaPressureBand {
    match status {
        RuntimeDoctorQuotaWindowStatus::Ready => RuntimeDoctorQuotaPressureBand::Healthy,
        RuntimeDoctorQuotaWindowStatus::Thin => RuntimeDoctorQuotaPressureBand::Thin,
        RuntimeDoctorQuotaWindowStatus::Critical => RuntimeDoctorQuotaPressureBand::Critical,
        RuntimeDoctorQuotaWindowStatus::Exhausted => RuntimeDoctorQuotaPressureBand::Exhausted,
        RuntimeDoctorQuotaWindowStatus::Unknown => RuntimeDoctorQuotaPressureBand::Unknown,
    }
}

#[cfg(feature = "state-summary-mojo")]
pub(super) fn runtime_doctor_quota_status_at(
    status: RuntimeDoctorQuotaWindowStatus,
    reset_at: i64,
    now: i64,
) -> RuntimeDoctorQuotaWindowStatus {
    if reset_at != i64::MAX && reset_at <= now {
        RuntimeDoctorQuotaWindowStatus::Ready
    } else {
        status
    }
}

#[cfg(feature = "state-summary-mojo")]
pub(super) fn runtime_doctor_quota_pressure_band_reason(
    band: RuntimeDoctorQuotaPressureBand,
) -> &'static str {
    match band {
        RuntimeDoctorQuotaPressureBand::Healthy => "quota_healthy",
        RuntimeDoctorQuotaPressureBand::Thin => "quota_thin",
        RuntimeDoctorQuotaPressureBand::Critical => "quota_critical",
        RuntimeDoctorQuotaPressureBand::Exhausted => "quota_exhausted",
        RuntimeDoctorQuotaPressureBand::Unknown => "quota_unknown",
    }
}

#[cfg(feature = "state-summary-mojo")]
pub(super) fn runtime_doctor_quota_window_status_reason(
    status: RuntimeDoctorQuotaWindowStatus,
) -> &'static str {
    match status {
        RuntimeDoctorQuotaWindowStatus::Ready => "ready",
        RuntimeDoctorQuotaWindowStatus::Thin => "thin",
        RuntimeDoctorQuotaWindowStatus::Critical => "critical",
        RuntimeDoctorQuotaWindowStatus::Exhausted => "exhausted",
        RuntimeDoctorQuotaWindowStatus::Unknown => "unknown",
    }
}

pub fn runtime_doctor_quota_freshness_label(
    snapshot: Option<&RuntimeDoctorUsageSnapshot>,
    now: i64,
    stale_grace_seconds: i64,
) -> &'static str {
    let Some(snapshot) = snapshot else {
        return "missing";
    };
    // Any active hold keeps the snapshot fresh, including when the other hold expired.
    let hold_until = [
        (snapshot.five_hour_status, snapshot.five_hour_reset_at),
        (snapshot.weekly_status, snapshot.weekly_reset_at),
    ]
    .into_iter()
    .filter_map(|(status, reset_at)| {
        (status == RuntimeDoctorQuotaWindowStatus::Exhausted && reset_at != i64::MAX)
            .then_some(reset_at)
    })
    .max();
    let fresh = hold_until.map_or_else(
        || now.saturating_sub(snapshot.checked_at) <= stale_grace_seconds,
        |until| until > now,
    );
    if fresh { "fresh" } else { "stale" }
}
