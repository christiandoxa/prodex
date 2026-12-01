use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GeminiBucketNumericOutput {
    remaining: Option<i64>,
    total: Option<i64>,
    exhausted: bool,
}

fn gemini_bucket_percent(bucket: &GeminiQuotaBucket) -> Option<i64> {
    bucket
        .remaining_fraction
        .map(|fraction| round_f64(fraction * 100.0))
}

fn gemini_bucket_numeric(bucket: &GeminiQuotaBucket) -> GeminiBucketNumericOutput {
    let remaining_percent = gemini_bucket_percent(bucket);
    let (remaining, total) = match bucket.remaining_amount.as_deref() {
        None => (remaining_percent, remaining_percent.map(|_| 100)),
        Some(text) => {
            let amount = text.trim().parse::<i64>().ok();
            let total = amount.and_then(|amount| {
                bucket
                    .remaining_fraction
                    .filter(|fraction| *fraction > 0.0)
                    .map(|fraction| round_f64(amount as f64 / fraction))
                    .filter(|total| *total >= amount)
            });
            (amount, total)
        }
    };
    GeminiBucketNumericOutput {
        remaining,
        total,
        exhausted: bucket
            .remaining_fraction
            .is_some_and(|fraction| fraction <= 0.0)
            || remaining.is_some_and(|remaining| remaining <= 0),
    }
}

fn gemini_bucket_label(bucket: &GeminiQuotaBucket) -> String {
    if let Some(model) = bucket
        .model_id
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty())
    {
        return model.strip_prefix("models/").unwrap_or(model).to_owned();
    }
    bucket
        .token_type
        .as_deref()
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map_or_else(|| "gemini".to_owned(), str::to_ascii_lowercase)
}

pub(super) fn gemini_main_remaining_percent(info: &GeminiQuotaInfo) -> Option<i64> {
    info.buckets.iter().filter_map(gemini_bucket_percent).min()
}

pub fn gemini_quota_is_ready(info: &GeminiQuotaInfo) -> bool {
    !info.buckets.is_empty()
        && info
            .buckets
            .iter()
            .all(|bucket| !gemini_bucket_numeric(bucket).exhausted)
}

pub fn format_gemini_quota_status(info: &GeminiQuotaInfo) -> String {
    if info.buckets.is_empty() {
        "Unknown"
    } else if gemini_quota_is_ready(info) {
        "Ready"
    } else {
        "Blocked"
    }
    .to_owned()
}

fn gemini_bucket_summary(label: &str, numeric: GeminiBucketNumericOutput) -> String {
    match (numeric.remaining, numeric.total) {
        (Some(remaining), Some(total)) => format!("{label} {remaining}/{total}"),
        (Some(remaining), None) => format!("{label} {remaining}"),
        (None, _) => format!("{label} quota unknown"),
    }
}

pub(super) fn format_gemini_bucket_summaries(info: &GeminiQuotaInfo) -> Vec<String> {
    info.buckets
        .iter()
        .map(|bucket| {
            gemini_bucket_summary(&gemini_bucket_label(bucket), gemini_bucket_numeric(bucket))
        })
        .collect()
}

pub fn format_gemini_main_quota(info: &GeminiQuotaInfo) -> String {
    let count = info.buckets.len();
    if count == 0 {
        return "-".to_owned();
    }
    if let Some(percent) = gemini_main_remaining_percent(info) {
        if count == 1 {
            return format!("gemini {percent}%");
        }
        return format!("gemini {percent}% ({count} buckets)");
    }
    info.buckets
        .iter()
        .filter_map(|bucket| gemini_bucket_numeric(bucket).remaining)
        .min()
        .map_or_else(
            || "gemini quota unknown".to_owned(),
            |remaining| format!("gemini {remaining}"),
        )
}

pub(super) fn gemini_reset_epoch(info: &GeminiQuotaInfo) -> Option<i64> {
    info.buckets
        .iter()
        .filter_map(|bucket| bucket.reset_time.as_deref())
        .filter_map(parse_gemini_reset_time)
        .min()
}

pub fn format_gemini_reset_summary(info: &GeminiQuotaInfo) -> Option<String> {
    let reset = info
        .buckets
        .iter()
        .filter_map(|bucket| bucket.reset_time.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .min_by_key(|value| parse_gemini_reset_time(value).unwrap_or(i64::MAX))?;
    Some(reset.to_string())
}

fn parse_gemini_reset_time(value: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(value.trim())
        .ok()
        .map(|datetime| datetime.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_counter_text_preserves_numeric_and_rendered_outputs() {
        let counters = [
            None,
            Some(""),
            Some("bad"),
            Some("　+42\t"),
            Some("0"),
            Some("-2"),
            Some("-9223372036854775808"),
            Some("9223372036854775807"),
            Some("9223372036854775808"),
            Some("4 2"),
        ];
        let buckets = counters
            .iter()
            .map(|amount| GeminiQuotaBucket {
                remaining_amount: amount.map(str::to_string),
                remaining_fraction: Some(0.5),
                reset_time: None,
                token_type: None,
                model_id: None,
            })
            .collect::<Vec<_>>();
        let numeric = buckets
            .iter()
            .map(gemini_bucket_numeric)
            .collect::<Vec<_>>();
        assert_eq!(numeric[0].remaining, Some(50));
        assert_eq!(numeric[1].remaining, None);
        assert_eq!(numeric[3].remaining, Some(42));
        assert_eq!(gemini_bucket_percent(&buckets[3]), Some(50));
        assert_eq!(numeric[6].remaining, Some(i64::MIN));
        assert_eq!(numeric[7].remaining, Some(i64::MAX));
        assert_eq!(numeric[8].remaining, None);
        let info = GeminiQuotaInfo {
            email: None,
            plan: None,
            project_id: None,
            buckets,
        };
        let summaries = format_gemini_bucket_summaries(&info);
        assert_eq!(summaries[0], "gemini 50/100");
        assert_eq!(summaries[1], "gemini quota unknown");
        assert_eq!(summaries[3], "gemini 42/84");
        assert!(!gemini_quota_is_ready(&info));
        assert_eq!(format_gemini_quota_status(&info), "Blocked");
    }

    #[test]
    fn gemini_quota_summary_counts_more_than_1024_buckets() {
        let bucket = GeminiQuotaBucket {
            remaining_amount: Some("50".to_string()),
            remaining_fraction: Some(0.5),
            reset_time: None,
            token_type: None,
            model_id: None,
        };
        let mut buckets = vec![bucket; 1_025];
        let last = buckets.last_mut().expect("nonempty bucket list");
        last.remaining_amount = Some("0".to_string());
        last.remaining_fraction = Some(0.0);
        let info = GeminiQuotaInfo {
            email: None,
            plan: None,
            project_id: None,
            buckets,
        };
        assert_eq!(gemini_main_remaining_percent(&info), Some(0));
        assert!(!gemini_quota_is_ready(&info));
        assert_eq!(format_gemini_main_quota(&info), "gemini 0% (1025 buckets)");
    }
}
