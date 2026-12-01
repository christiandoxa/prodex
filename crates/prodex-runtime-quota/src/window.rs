use chrono::Local;
use prodex_quota::{
    RuntimeQuotaWindowStatus, RuntimeQuotaWindowSummary, UsageResponse, find_main_window,
    openai_quota_runtime_window_pair,
};
use runtime_proxy_crate as runtime_proxy;

pub fn runtime_quota_window_summary_to_proxy(
    window: RuntimeQuotaWindowSummary,
) -> runtime_proxy::RuntimeProxyQuotaWindowSummary {
    runtime_proxy::RuntimeProxyQuotaWindowSummary {
        status: window.status,
        remaining_percent: window.remaining_percent,
        reset_at: window.reset_at,
    }
}

pub fn runtime_quota_window_summary_from_proxy(
    window: runtime_proxy::RuntimeProxyQuotaWindowSummary,
) -> RuntimeQuotaWindowSummary {
    RuntimeQuotaWindowSummary {
        status: window.status,
        remaining_percent: window.remaining_percent,
        reset_at: window.reset_at,
    }
}

pub fn runtime_quota_window_observation(
    usage: &UsageResponse,
    label: &str,
) -> Option<runtime_proxy::RuntimeProxyQuotaWindowObservation> {
    runtime_quota_window_observation_at(usage, label, Local::now().timestamp())
}

pub fn runtime_quota_window_observation_at(
    usage: &UsageResponse,
    label: &str,
    now: i64,
) -> Option<runtime_proxy::RuntimeProxyQuotaWindowObservation> {
    let pair = openai_quota_runtime_window_pair(usage)?;
    let snapshot = prodex_quota::required_window_snapshot_for_pair_at(pair, label, now)?;

    Some(runtime_proxy::RuntimeProxyQuotaWindowObservation {
        remaining_percent: snapshot.remaining_percent,
        reset_at: snapshot.reset_at,
        pressure_score: snapshot.pressure_score,
    })
}

pub fn runtime_quota_window_observation_for_model(
    usage: &UsageResponse,
    label: &str,
    model: Option<&str>,
) -> Option<runtime_proxy::RuntimeProxyQuotaWindowObservation> {
    runtime_quota_window_observation_for_model_at(usage, label, model, Local::now().timestamp())
}

pub fn runtime_quota_window_observation_for_model_at(
    usage: &UsageResponse,
    label: &str,
    model: Option<&str>,
    now: i64,
) -> Option<runtime_proxy::RuntimeProxyQuotaWindowObservation> {
    let pair = prodex_quota::openai_quota_runtime_window_pair_for_model(usage, model)?;
    find_main_window(pair, label)?;
    let snapshot = prodex_quota::required_window_snapshot_for_pair_at(pair, label, now)?;
    Some(runtime_proxy::RuntimeProxyQuotaWindowObservation {
        remaining_percent: snapshot.remaining_percent,
        reset_at: snapshot.reset_at,
        pressure_score: snapshot.pressure_score,
    })
}

pub fn runtime_quota_window_status_reason(status: RuntimeQuotaWindowStatus) -> &'static str {
    runtime_proxy::runtime_proxy_quota_window_status_reason(status)
}

pub fn runtime_quota_window_summary(
    observation: Option<runtime_proxy::RuntimeProxyQuotaWindowObservation>,
) -> RuntimeQuotaWindowSummary {
    runtime_quota_window_summary_from_proxy(runtime_proxy::runtime_proxy_quota_window_summary(
        observation,
    ))
}

pub fn runtime_quota_window_summary_from_usage_snapshot_at(
    status: RuntimeQuotaWindowStatus,
    remaining_percent: i64,
    reset_at: i64,
    now: i64,
) -> RuntimeQuotaWindowSummary {
    runtime_quota_window_summary_from_proxy(
        runtime_proxy::runtime_proxy_quota_window_summary_from_usage_snapshot_at(
            status,
            remaining_percent,
            reset_at,
            now,
        ),
    )
}

pub fn runtime_quota_window_usable_for_auto_rotate(status: RuntimeQuotaWindowStatus) -> bool {
    runtime_proxy::runtime_quota_window_usable_for_auto_rotate(status)
}
