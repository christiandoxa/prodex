use super::*;

const COPILOT_FEATURES: [&str; 2] = ["chat", "completions"];

fn copilot_feature_values(info: &CopilotQuotaInfo, feature: &str) -> Option<(i64, Option<i64>)> {
    let total = info.monthly_quotas.get(feature).copied();
    let remaining = info.limited_user_quotas.get(feature).copied().or(total)?;
    Some((remaining, total))
}

pub(super) fn copilot_main_remaining_percent(info: &CopilotQuotaInfo) -> Option<i64> {
    COPILOT_FEATURES
        .into_iter()
        .filter_map(|feature| {
            let (remaining, total) = copilot_feature_values(info, feature)?;
            let total = total.filter(|total| *total > 0)?;
            Some(prodex_mojo_core::quota::round_f64(
                remaining as f64 / total as f64 * 100.0,
            ))
        })
        .min()
}

pub fn copilot_quota_is_ready(info: &CopilotQuotaInfo) -> bool {
    COPILOT_FEATURES.into_iter().all(|feature| {
        copilot_feature_values(info, feature).is_none_or(|(remaining, _)| remaining > 0)
    })
}

pub fn format_copilot_quota_status(info: &CopilotQuotaInfo) -> String {
    if copilot_quota_is_ready(info) {
        "Ready"
    } else {
        "Blocked"
    }
    .to_owned()
}

pub fn format_copilot_main_quota(info: &CopilotQuotaInfo) -> String {
    let mut entries = COPILOT_FEATURES
        .into_iter()
        .zip(["chat", "comp"])
        .filter_map(|(feature, label)| {
            let (remaining, total) = copilot_feature_values(info, feature)?;
            Some(match total {
                Some(total) => format!("{label} {remaining}/{total}"),
                None => format!("{label} {remaining}"),
            })
        });
    match (entries.next(), entries.next()) {
        (Some(first), Some(second)) => format!("{first} | {second}"),
        (Some(entry), None) => entry,
        (None, _) => "-".to_owned(),
    }
}

pub(super) fn copilot_reset_epoch(info: &CopilotQuotaInfo) -> Option<i64> {
    let date =
        chrono::NaiveDate::parse_from_str(info.limited_user_reset_date.as_deref()?, "%Y-%m-%d")
            .ok()?;
    let datetime = date.and_hms_opt(0, 0, 0)?;
    Local
        .resolve_local_datetime(&datetime)
        .earliest()
        .map(|value| value.timestamp())
}

pub fn format_copilot_reset_summary(info: &CopilotQuotaInfo) -> Option<String> {
    Some(format!(
        "monthly {}",
        info.limited_user_reset_date.as_deref()?.trim()
    ))
}
