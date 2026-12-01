use super::frame::AllQuotaWatchTuiRow;
use super::*;

struct SnapshotFields<'a> {
    account: Option<&'a str>,
    plan: Option<&'a str>,
    main: String,
    status: String,
    reset: Option<String>,
}

fn snapshot_fields(snapshot: &ProviderQuotaSnapshot, compact: bool) -> SnapshotFields<'_> {
    match snapshot {
        ProviderQuotaSnapshot::OpenAi(usage) => SnapshotFields {
            account: usage.email.as_deref(),
            plan: usage.plan_type.as_deref(),
            main: if compact {
                format_main_windows_compact(usage)
            } else {
                format_main_windows(usage)
            },
            status: format_openai_quota_status(usage),
            reset: Some(prodex_quota::format_main_reset_summary(usage)),
        },
        ProviderQuotaSnapshot::Copilot(info) => SnapshotFields {
            account: info.login.as_deref(),
            plan: info
                .copilot_plan
                .as_deref()
                .or(info.access_type_sku.as_deref()),
            main: format_copilot_main_quota(info),
            status: format_copilot_quota_status(info),
            reset: format_copilot_reset_summary(info),
        },
        ProviderQuotaSnapshot::Gemini(info) => SnapshotFields {
            account: info.email.as_deref(),
            plan: info.plan.as_deref(),
            main: format_gemini_main_quota(info),
            status: format_gemini_quota_status(info),
            reset: format_gemini_reset_summary(info),
        },
        ProviderQuotaSnapshot::External(info) => SnapshotFields {
            account: info.account.as_deref(),
            plan: info.plan.as_deref(),
            main: info.main.clone(),
            status: info.status.clone(),
            reset: info.reset.clone(),
        },
    }
}

fn table_value(value: Option<&str>) -> &str {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("-")
}

fn reset_credit_summary(snapshot: &ProviderQuotaSnapshot) -> Option<String> {
    if let ProviderQuotaSnapshot::OpenAi(usage) = snapshot {
        usage
            .rate_limit_reset_credits
            .as_ref()
            .map(prodex_quota::format_reset_credits)
    } else {
        None
    }
}

pub(super) fn build_all_quota_watch_tui_row(
    report: &QuotaReport,
    detail: bool,
) -> AllQuotaWatchTuiRow {
    let (fields, detail) = match &report.result {
        Ok(snapshot) => {
            let fields = snapshot_fields(snapshot, true);
            let detail = detail.then(|| table_detail(report, snapshot, &fields));
            (fields, detail)
        }
        Err(error) => (
            SnapshotFields {
                account: None,
                plan: None,
                main: "-".to_string(),
                status: format_quota_error_status(error),
                reset: None,
            },
            detail.then(|| prodex_quota::format_quota_error_detail(error)),
        ),
    };
    AllQuotaWatchTuiRow {
        profile: report.name.clone(),
        current: if report.active { "*" } else { "" }.to_string(),
        auth: report.auth.label.clone(),
        account: table_value(fields.account).to_string(),
        plan: table_value(fields.plan).to_string(),
        status: fields.status,
        remaining: fields.main,
        detail,
    }
}

fn table_detail(
    report: &QuotaReport,
    snapshot: &ProviderQuotaSnapshot,
    fields: &SnapshotFields<'_>,
) -> String {
    let mut reset = fields.reset.as_deref().unwrap_or("unavailable").to_string();
    if let Some(credits) = reset_credit_summary(snapshot) {
        reset.push_str("; reset credits: ");
        reset.push_str(&credits);
    }
    let (windows, credits) = match reset.split_once("; reset credits:") {
        Some((windows, credits)) => (windows, Some(credits.trim())),
        None => (reset.as_str(), None),
    };
    let mut detail = format!("resets: {windows}");
    if matches!(snapshot, ProviderQuotaSnapshot::OpenAi(_))
        && fields
            .account
            .is_some_and(|account| !account.trim().is_empty())
    {
        let workspace_name = report.workspace_name.as_deref().unwrap_or("").trim();
        let workspace_id = report.workspace_id.as_deref().unwrap_or("").trim();
        if !workspace_name.is_empty() || !workspace_id.is_empty() {
            detail.push_str(" | workspace: ");
            detail.push_str(if workspace_name.is_empty() {
                report.name.trim()
            } else {
                workspace_name
            });
        }
    }
    if let Some(credits) = credits {
        detail.push_str(" | reset credits: ");
        detail.push_str(credits);
    }
    if let ProviderQuotaSnapshot::OpenAi(usage) = snapshot {
        for value in prodex_quota::format_openai_additional_limit_summaries(usage) {
            detail.push_str(" | ");
            detail.push_str(&value);
        }
    }
    detail
}

pub(super) fn quota_watch_profile_fields(
    updated: &str,
    snapshot: &ProviderQuotaSnapshot,
    detail: bool,
) -> Vec<(String, String)> {
    let display = snapshot_fields(snapshot, false);
    let mut fields = vec![
        (
            "Account".to_string(),
            table_value(display.account).to_string(),
        ),
        ("Plan".to_string(), table_value(display.plan).to_string()),
        ("Status".to_string(), display.status),
        ("Main".to_string(), display.main),
    ];
    let mut reset = display.reset.unwrap_or_else(|| "unavailable".to_string());
    if matches!(snapshot, ProviderQuotaSnapshot::OpenAi(_)) {
        let credits = reset_credit_summary(snapshot);
        if detail {
            if let Some(credits) = credits {
                reset.push_str("; reset credits: ");
                reset.push_str(&credits);
            }
            fields.push(("Reset".to_string(), reset));
        } else if let Some(credits) = credits {
            fields.push(("Reset credits".to_string(), credits));
        }
    } else {
        fields.push(("Reset".to_string(), reset));
    }
    fields.push(("Last Updated".to_string(), updated.to_string()));
    fields
}

#[cfg(test)]
#[path = "frame_data_tests.rs"]
mod tests;
