use super::*;

pub fn window_label(seconds: Option<i64>) -> String {
    match seconds {
        None => "usage".to_owned(),
        Some(17_700..=18_300) => "5h".to_owned(),
        Some(601_200..=608_400) => "weekly".to_owned(),
        Some(2_505_600..=2_678_400) => "monthly".to_owned(),
        Some(seconds) => format!("{seconds}s"),
    }
}

pub fn format_reset_time(epoch: Option<i64>) -> String {
    format_local_epoch(epoch, "%Y-%m-%d %H:%M")
}

pub fn format_precise_reset_time(epoch: Option<i64>) -> String {
    format_local_epoch(epoch, "%Y-%m-%d %H:%M:%S")
}

pub fn format_reset_credits(credits: &crate::RateLimitResetCreditsSummary) -> String {
    let available = credits.available_count;
    if available <= 0 {
        return format!("{available} available");
    }
    let expiry = match credits.next_expiry {
        crate::RateLimitResetCreditExpiry::At(epoch) => Local
            .timestamp_opt(epoch, 0)
            .single()
            .map(|value| value.format("%Y-%m-%d %H:%M:%S %:z").to_string()),
        crate::RateLimitResetCreditExpiry::Never => {
            return format!("{available} available | next expiry: never");
        }
        crate::RateLimitResetCreditExpiry::Unavailable => None,
    };
    let expiry = expiry.as_deref().unwrap_or("unavailable");
    format!("{available} available | next expiry: {expiry}")
}

pub fn format_quota_snapshot_time(epoch: Option<i64>) -> String {
    format_local_epoch(epoch, "%Y-%m-%d %H:%M:%S")
}

fn format_local_epoch(epoch: Option<i64>, pattern: &str) -> String {
    let Some(epoch) = epoch else {
        return "-".to_string();
    };

    Local
        .timestamp_opt(epoch, 0)
        .single()
        .map(|dt| dt.format(pattern).to_string())
        .unwrap_or_else(|| epoch.to_string())
}
