use super::{RuntimeQuotaPressureBand, RuntimeQuotaWindowStatus, RuntimeQuotaWindowSummary};

pub(super) fn quota_window_status(
    remaining_percent: i64,
    has_window: bool,
) -> RuntimeQuotaWindowStatus {
    RuntimeQuotaWindowStatus::from_remaining_percent(has_window.then_some(remaining_percent))
}

pub fn quota_pressure_band_from_windows(
    five_hour: RuntimeQuotaWindowSummary,
    weekly: RuntimeQuotaWindowSummary,
) -> RuntimeQuotaPressureBand {
    quota_pressure_band_from_window_status(five_hour.status.max(weekly.status))
}

pub fn quota_pressure_band_from_window_status(
    status: RuntimeQuotaWindowStatus,
) -> RuntimeQuotaPressureBand {
    match status {
        RuntimeQuotaWindowStatus::Ready => RuntimeQuotaPressureBand::Healthy,
        RuntimeQuotaWindowStatus::Thin => RuntimeQuotaPressureBand::Thin,
        RuntimeQuotaWindowStatus::Critical => RuntimeQuotaPressureBand::Critical,
        RuntimeQuotaWindowStatus::Exhausted => RuntimeQuotaPressureBand::Exhausted,
        RuntimeQuotaWindowStatus::Unknown => RuntimeQuotaPressureBand::Unknown,
    }
}
