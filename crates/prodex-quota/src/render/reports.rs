use super::*;

#[derive(Debug)]
struct QuotaReportViewData {
    remaining: String,
    status: String,
    resets: Option<String>,
}
pub fn render_quota_reports(reports: &[QuotaReport], detail: bool) -> String {
    render_quota_reports_with_layout(reports, detail, None, current_cli_width())
}

pub fn render_quota_reports_with_layout(
    reports: &[QuotaReport],
    detail: bool,
    max_lines: Option<usize>,
    total_width: usize,
) -> String {
    render_quota_reports_window_with_layout(reports, detail, max_lines, total_width, 0, false)
        .output
}

pub fn render_quota_reports_window_with_layout(
    reports: &[QuotaReport],
    detail: bool,
    max_lines: Option<usize>,
    total_width: usize,
    start_profile: usize,
    interactive_scroll_hint: bool,
) -> RenderedQuotaReportWindow {
    render_quota_reports_window_with_sort(
        reports,
        detail,
        max_lines,
        total_width,
        start_profile,
        interactive_scroll_hint,
        QuotaReportSort::Remaining,
    )
}

pub fn render_quota_reports_window_with_sort(
    reports: &[QuotaReport],
    detail: bool,
    max_lines: Option<usize>,
    total_width: usize,
    start_profile: usize,
    interactive_scroll_hint: bool,
    sort: QuotaReportSort,
) -> RenderedQuotaReportWindow {
    let sorted = sort_quota_reports_for_display_with_sort(reports, sort);
    let total_profiles = sorted.len();
    let start_profile = start_profile.min(total_profiles.saturating_sub(1));
    let mut lines = quota_report_header_lines(reports, total_width);
    let header_lines = lines.len();
    let shown_profiles = append_quota_profile_sections(
        &mut lines,
        &sorted,
        detail,
        max_lines,
        total_width,
        start_profile,
    );
    let hidden_before = start_profile;
    let hidden_after = total_profiles - start_profile - shown_profiles;
    if (hidden_before > 0 || hidden_after > 0) && max_lines.is_none_or(|limit| lines.len() < limit)
    {
        let notice = if interactive_scroll_hint {
            format!(
                "profiles {}-{} of {total_profiles}; {hidden_before} above, {hidden_after} below",
                start_profile.saturating_add(1),
                start_profile.saturating_add(shown_profiles)
            )
        } else {
            format!(
                "showing {shown_profiles} of {total_profiles} profile(s) due to terminal height"
            )
        };
        lines.push(notice);
    }
    if lines.len() == header_lines && total_profiles == 0 {
        lines.push("No quota profiles.".to_string());
    }
    if let Some(limit) = max_lines {
        lines.truncate(limit);
    }

    RenderedQuotaReportWindow {
        output: lines.join("\n"),
        shown_profiles,
        total_profiles,
        start_profile,
        hidden_before,
        hidden_after,
    }
}

/// The first offset that shows the final page, clamped to the final profile.
pub fn quota_report_max_scroll_offset(
    reports: &[QuotaReport],
    detail: bool,
    max_lines: usize,
    total_width: usize,
    sort: QuotaReportSort,
) -> usize {
    if reports.len() <= 1 {
        return 0;
    }
    let sorted = sort_quota_reports_for_display_with_sort(reports, sort);
    let header_lines = quota_report_header_lines(reports, total_width).len();
    let mut remaining = max_lines.saturating_sub(header_lines);
    for (index, report) in sorted.iter().enumerate().rev() {
        let section_lines = render_quota_report_section(report, detail, total_width).len();
        if !quota_section_fits(remaining, section_lines, index > 0) {
            return (index + 1).min(sorted.len() - 1);
        }
        remaining -= section_lines;
    }
    0
}

fn quota_report_header_lines(reports: &[QuotaReport], total_width: usize) -> Vec<String> {
    let header = if total_width < 60 {
        "PROFILE · AUTH · STATUS"
    } else {
        "PROFILE · AUTH · ACCOUNT · PLAN · STATUS · REMAINING"
    };
    let mut lines = vec![
        section_header_with_width("Quota Overview", total_width),
        header.to_string(),
    ];
    for (label, value) in quota_pool_summary_fields(reports) {
        lines.extend(wrap_text(&format!("{label}: {value}"), total_width.max(1)));
    }
    lines
}

fn append_quota_profile_sections(
    lines: &mut Vec<String>,
    sorted: &[&QuotaReport],
    detail: bool,
    max_lines: Option<usize>,
    total_width: usize,
    start_profile: usize,
) -> usize {
    let mut shown_profiles = 0;
    for report in sorted.iter().skip(start_profile) {
        let section = render_quota_report_section(report, detail, total_width);
        let needs_notice = start_profile > 0 || shown_profiles + 1 < sorted.len() - start_profile;
        if max_lines.is_some_and(|limit| {
            !quota_section_fits(
                limit.saturating_sub(lines.len()),
                section.len(),
                needs_notice,
            )
        }) {
            break;
        }
        lines.extend(section);
        shown_profiles += 1;
    }
    shown_profiles
}

fn quota_section_fits(available: usize, section: usize, needs_notice: bool) -> bool {
    available
        .checked_sub(section)
        .is_some_and(|remaining| !needs_notice || remaining > 0)
}

fn render_quota_report_section(
    report: &QuotaReport,
    detail: bool,
    total_width: usize,
) -> Vec<String> {
    let (account, plan) = quota_report_account_and_plan(report);
    let view = quota_report_view_data(report);
    let active = if report.active { "*" } else { " " };
    let summary = format!(
        "{active} {} · {} · {account} · {plan} · {} · {}",
        report.name, report.auth.label, view.status, view.remaining
    );
    let mut lines = wrap_text(&summary, total_width.max(1));
    if detail {
        if let Some(workspace) = quota_report_workspace_label(report) {
            lines.extend(wrap_text(
                &format!("  workspace: {workspace}"),
                total_width.max(1),
            ));
        }
        if let Some(resets) = view.resets.as_deref() {
            lines.extend(wrap_text(resets, total_width.max(1)));
        }
        if let Ok(ProviderQuotaSnapshot::OpenAi(usage)) = &report.result {
            for line in format_openai_additional_limit_summaries(usage) {
                lines.extend(wrap_text(&format!("  {line}"), total_width.max(1)));
            }
        }
    }
    lines
}

fn quota_report_account_and_plan(report: &QuotaReport) -> (&str, &str) {
    let (account, plan) = match &report.result {
        Ok(ProviderQuotaSnapshot::OpenAi(usage)) => {
            (usage.email.as_deref(), usage.plan_type.as_deref())
        }
        Ok(ProviderQuotaSnapshot::Copilot(info)) => (
            info.login.as_deref(),
            info.copilot_plan
                .as_deref()
                .or(info.access_type_sku.as_deref()),
        ),
        Ok(ProviderQuotaSnapshot::Gemini(info)) => (info.email.as_deref(), info.plan.as_deref()),
        Ok(ProviderQuotaSnapshot::External(info)) => {
            (info.account.as_deref(), info.plan.as_deref())
        }
        Err(_) => (None, None),
    };
    (display_optional(account), display_optional(plan))
}

fn quota_report_view_data(report: &QuotaReport) -> QuotaReportViewData {
    match &report.result {
        Ok(ProviderQuotaSnapshot::OpenAi(usage)) => QuotaReportViewData {
            remaining: format_main_windows_compact(usage),
            status: format_openai_quota_status(usage),
            resets: Some(match usage.rate_limit_reset_credits.as_ref() {
                Some(credits) => format!(
                    "resets: {}; reset credits: {}",
                    format_main_reset_summary(usage),
                    format_reset_credits(credits)
                ),
                None => format!("resets: {}", format_main_reset_summary(usage)),
            }),
        },
        Ok(ProviderQuotaSnapshot::Copilot(info)) => QuotaReportViewData {
            remaining: format_copilot_main_quota(info),
            status: format_copilot_quota_status(info),
            resets: format_copilot_reset_summary(info).map(|reset| format!("resets: {reset}")),
        },
        Ok(ProviderQuotaSnapshot::Gemini(info)) => QuotaReportViewData {
            remaining: format_gemini_main_quota(info),
            status: format_gemini_quota_status(info),
            resets: format_gemini_reset_summary(info).map(|reset| format!("resets: {reset}")),
        },
        Ok(ProviderQuotaSnapshot::External(info)) => QuotaReportViewData {
            remaining: info.main.clone(),
            status: info.status.clone(),
            resets: info.reset.as_ref().map(|reset| format!("resets: {reset}")),
        },
        Err(error) => QuotaReportViewData {
            remaining: "-".to_string(),
            status: format_quota_error_status(error),
            resets: Some(format_quota_error_detail(error)),
        },
    }
}

fn quota_report_workspace_label(report: &QuotaReport) -> Option<String> {
    if let Some(name) = report
        .workspace_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Some(name.to_owned());
    }
    let id = report.workspace_id.as_deref()?.trim();
    if id.is_empty() {
        return None;
    }
    if id.chars().take(25).count() <= 24 {
        return Some(id.to_owned());
    }
    let first = id.char_indices().nth(12)?.0;
    let last = id.char_indices().nth_back(5)?.0;
    Some(format!("{}...{}", &id[..first], &id[last..]))
}

pub fn format_openai_additional_limit_summaries(usage: &UsageResponse) -> Vec<String> {
    usage
        .additional_rate_limits
        .iter()
        .filter_map(|additional| {
            let name = additional
                .limit_name
                .as_deref()
                .or(additional.metered_feature.as_deref())
                .or(additional.limit_id.as_deref())
                .unwrap_or("Additional");
            let remaining = format_window_pair_compact(&additional.rate_limit);
            (remaining != "-").then(|| {
                format!(
                    "{name}: {remaining}; resets: {}",
                    format_additional_reset_pair(&additional.rate_limit)
                )
            })
        })
        .collect()
}

fn format_additional_reset_pair(rate_limit: &WindowPair) -> String {
    [
        rate_limit.primary_window.as_ref(),
        rate_limit.secondary_window.as_ref(),
    ]
    .into_iter()
    .flatten()
    .map(|window| {
        format!(
            "{} {}",
            window_label(window.limit_window_seconds),
            format_precise_reset_time(window.reset_at)
        )
    })
    .collect::<Vec<_>>()
    .join(" | ")
}

pub fn sort_quota_reports_for_display_with_sort(
    reports: &[QuotaReport],
    sort: QuotaReportSort,
) -> Vec<&QuotaReport> {
    sorted_quota_report_indexes_by(reports, sort)
        .into_iter()
        .map(|index| &reports[index])
        .collect()
}

pub fn sorted_quota_report_indexes(reports: &[QuotaReport]) -> Vec<usize> {
    sorted_quota_report_indexes_by(reports, QuotaReportSort::Remaining)
}

pub fn sorted_quota_report_indexes_by(
    reports: &[QuotaReport],
    sort: QuotaReportSort,
) -> Vec<usize> {
    let mut indexes = (0..reports.len()).collect::<Vec<_>>();
    indexes.sort_by_cached_key(|index| {
        let report = &reports[*index];
        let key = match sort {
            QuotaReportSort::Current => {
                QuotaSortKey::Current(!report.active, quota_report_rank(report))
            }
            QuotaReportSort::Remaining => {
                QuotaSortKey::Remaining(quota_report_rank(report), quota_report_reset(report))
            }
            QuotaReportSort::Profile => QuotaSortKey::Text(report.name.trim().to_ascii_lowercase()),
            QuotaReportSort::Auth => {
                QuotaSortKey::Text(report.auth.label.trim().to_ascii_lowercase())
            }
            QuotaReportSort::Account => QuotaSortKey::Text(
                quota_report_account_and_plan(report)
                    .0
                    .trim()
                    .to_ascii_lowercase(),
            ),
            QuotaReportSort::Plan => QuotaSortKey::Text(
                quota_report_account_and_plan(report)
                    .1
                    .trim()
                    .to_ascii_lowercase(),
            ),
        };
        (key, report.name.as_str())
    });
    indexes
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum QuotaSortKey {
    Current(bool, QuotaReportRank),
    Remaining(QuotaReportRank, i64),
    Text(String),
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum QuotaReportRank {
    Ready,
    Unavailable,
    Error,
}

fn quota_report_rank(report: &QuotaReport) -> QuotaReportRank {
    match &report.result {
        Ok(snapshot) if super::pool::provider_quota_snapshot_is_available(snapshot) => {
            QuotaReportRank::Ready
        }
        Ok(_) => QuotaReportRank::Unavailable,
        Err(_) => QuotaReportRank::Error,
    }
}

fn quota_report_reset(report: &QuotaReport) -> i64 {
    match &report.result {
        Ok(ProviderQuotaSnapshot::OpenAi(usage)) => usage.rate_limit.as_ref().and_then(|pair| {
            ["5h", "weekly"]
                .into_iter()
                .filter_map(|label| find_main_window(pair, label)?.reset_at)
                .min()
        }),
        Ok(ProviderQuotaSnapshot::Copilot(info)) => copilot_reset_epoch(info),
        Ok(ProviderQuotaSnapshot::Gemini(info)) => gemini_reset_epoch(info),
        Ok(ProviderQuotaSnapshot::External(_)) | Err(_) => None,
    }
    .unwrap_or(i64::MAX)
}
