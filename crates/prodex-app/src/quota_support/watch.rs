use super::*;
use crate::runtime_background::DashboardRefresh;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::borrow::Cow;

#[path = "watch_tui.rs"]
mod watch_tui;

#[cfg(test)]
use self::watch_tui::quota_watch_quit_key;
#[cfg(test)]
use self::watch_tui::{
    AllQuotaWatchTuiRow, AllQuotaWatchTuiTable, build_all_quota_watch_tui_frame,
    build_profile_quota_watch_tui_frame, quota_human_tui_spans, quota_watch_overview_height,
    quota_watch_table_text, quota_watch_tui_max_scroll_offset_for_snapshot,
    quota_watch_tui_table_lines,
};
pub(crate) use self::watch_tui::{
    quota_watch_enabled, render_all_quota_reports_once_tui, render_profile_quota_once_tui,
    watch_all_quotas, watch_quota,
};

#[derive(Debug, Clone)]
enum AllQuotaWatchSnapshot {
    Loading {
        updated: String,
    },
    Reports {
        updated: String,
        reports: Vec<QuotaReport>,
    },
    Empty {
        updated: String,
    },
    Error {
        updated: String,
        message: String,
    },
}

#[derive(Clone, Copy)]
struct AllQuotaWatchLayout {
    detail: bool,
    scroll_offset: usize,
    sort: QuotaReportSort,
    provider_filter: QuotaProviderFilter,
    provider_filter_locked: bool,
    total_width: usize,
    max_lines: Option<usize>,
}

const QUOTA_WATCH_INPUT_POLL_MS: u64 = 100;
const ALL_QUOTA_WATCH_AUTH_BACKOFF_POLL_SECONDS: u64 = 1;
const QUOTA_REFRESH_WORKER: &str = "prodex-quota-refresh";
enum QuotaWatchCommand {
    Up,
    Down,
    Sort,
    Filter,
    Update,
    Quit,
}
enum QuotaWatchCommandOutcome {
    Continue(usize),
    Sort,
    Filter,
    Update,
    Quit,
}

fn quota_watch_command(key: KeyEvent) -> Option<QuotaWatchCommand> {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q' | 'Q') => Some(QuotaWatchCommand::Quit),
        KeyCode::Char('c' | 'z') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            Some(QuotaWatchCommand::Quit)
        }
        KeyCode::Down | KeyCode::Char('j') => Some(QuotaWatchCommand::Down),
        KeyCode::Up | KeyCode::Char('k') => Some(QuotaWatchCommand::Up),
        KeyCode::Char('s') => Some(QuotaWatchCommand::Sort),
        KeyCode::Char('f') => Some(QuotaWatchCommand::Filter),
        KeyCode::Char('u' | 'U') => Some(QuotaWatchCommand::Update),
        _ => None,
    }
}

#[derive(Debug, Clone)]
struct ProfileQuotaWatchSnapshot {
    updated: String,
    quota: std::result::Result<ProviderQuotaSnapshot, String>,
}

type AllQuotaWatchRefresh = DashboardRefresh<AllQuotaWatchSnapshot>;
type ProfileQuotaWatchRefresh = DashboardRefresh<ProfileQuotaWatchSnapshot>;

fn render_quota_watch_error_panel(title: &str, message: &str) -> String {
    prodex_quota::render_quota_error_panel_with_width(
        title,
        message,
        terminal_ui::current_cli_width(),
    )
}

pub(crate) fn render_profile_quota_watch_output(
    profile_name: &str,
    quota_result: &std::result::Result<ProviderQuotaSnapshot, String>,
    detail: bool,
) -> String {
    match quota_result {
        Ok(quota) => render_profile_quota_snapshot_with_detail(profile_name, quota, detail),
        Err(err) => render_quota_watch_error_panel(&format!("Quota {profile_name}"), err),
    }
}

fn collect_all_quota_watch_snapshot(
    updated: &str,
    state_result: std::result::Result<AppState, String>,
    base_url: Option<&str>,
    auth_filter: &QuotaAuthFilter,
    provider_filter: QuotaProviderFilter,
) -> AllQuotaWatchSnapshot {
    match state_result {
        Ok(state) => {
            let reports =
                collect_quota_reports_with_filters(&state, base_url, auth_filter, provider_filter);
            if reports.is_empty() {
                AllQuotaWatchSnapshot::Empty {
                    updated: updated.to_string(),
                }
            } else {
                AllQuotaWatchSnapshot::Reports {
                    updated: updated.to_string(),
                    reports,
                }
            }
        }
        Err(err) => AllQuotaWatchSnapshot::Error {
            updated: updated.to_string(),
            message: err,
        },
    }
}

fn render_all_quota_watch_snapshot(
    snapshot: &AllQuotaWatchSnapshot,
    detail: bool,
    scroll_offset: usize,
    sort: QuotaReportSort,
    provider_filter: QuotaProviderFilter,
    provider_filter_locked: bool,
) -> String {
    match snapshot {
        AllQuotaWatchSnapshot::Loading { updated: _updated } => {
            render_quota_watch_error_panel("Quota", "Loading quota data...")
        }
        AllQuotaWatchSnapshot::Reports {
            updated: _updated,
            reports,
        } => render_all_quota_watch_report_output(
            reports,
            detail,
            scroll_offset,
            sort,
            provider_filter,
            provider_filter_locked,
        ),
        AllQuotaWatchSnapshot::Empty { updated: _updated } => {
            render_quota_watch_error_panel("Quota", "No profiles configured")
        }
        AllQuotaWatchSnapshot::Error {
            updated: _updated,
            message,
        } => render_quota_watch_error_panel("Quota", message),
    }
}

fn render_all_quota_watch_report_output(
    reports: &[QuotaReport],
    detail: bool,
    scroll_offset: usize,
    sort: QuotaReportSort,
    provider_filter: QuotaProviderFilter,
    provider_filter_locked: bool,
) -> String {
    render_all_quota_watch_report_output_with_layout(
        reports,
        AllQuotaWatchLayout {
            detail,
            scroll_offset,
            sort,
            provider_filter,
            provider_filter_locked,
            total_width: current_cli_width(),
            max_lines: quota_watch_available_report_lines(""),
        },
    )
}

fn render_all_quota_watch_report_output_with_layout(
    reports: &[QuotaReport],
    layout: AllQuotaWatchLayout,
) -> String {
    let filtered_reports = filter_quota_reports_by_provider(reports, layout.provider_filter);
    let window = render_quota_reports_window_with_sort(
        &filtered_reports,
        layout.detail,
        layout.max_lines,
        layout.total_width,
        layout.scroll_offset,
        true,
        layout.sort,
    );

    let mut output = quota_watch_without_interactive_scroll_notice(&window.output);
    output.push_str("\n\n");
    let provider_hint = if layout.provider_filter_locked {
        "provider fixed"
    } else {
        "f provider"
    };
    let range = quota_watch_scroll_range(&window)
        .map(|range| format!(" | {range}"))
        .unwrap_or_default();
    output.push_str(&format!(
        "sort: {} | filter: {}{} | u update | s sort | {} | j/k/Up/Down scroll | q quit",
        layout.sort.label(),
        layout.provider_filter.label(),
        range,
        provider_hint
    ));
    output
}

fn quota_watch_without_interactive_scroll_notice(output: &str) -> String {
    let mut lines = output.lines().map(str::to_string).collect::<Vec<_>>();
    if lines
        .last()
        .is_some_and(|line| line.starts_with("press Up/Down to scroll profiles "))
    {
        lines.pop();
        if lines.last().is_some_and(|line| line.is_empty()) {
            lines.pop();
        }
    }
    lines.join("\n")
}

fn quota_watch_scroll_range(window: &RenderedQuotaReportWindow) -> Option<String> {
    if window.total_profiles == 0 || (window.hidden_before == 0 && window.hidden_after == 0) {
        return None;
    }
    if window.shown_profiles == 0 {
        return Some(format!(
            "0/{} visible; {} above, {} below",
            window.total_profiles, window.hidden_before, window.hidden_after
        ));
    }
    let first_visible = window.start_profile.saturating_add(1);
    let last_visible = window.start_profile.saturating_add(window.shown_profiles);
    Some(format!(
        "{first_visible}-{last_visible}/{}; {} above, {} below",
        window.total_profiles, window.hidden_before, window.hidden_after
    ))
}

fn filter_quota_reports_by_provider(
    reports: &[QuotaReport],
    provider_filter: QuotaProviderFilter,
) -> Cow<'_, [QuotaReport]> {
    if provider_filter == QuotaProviderFilter::All {
        return Cow::Borrowed(reports);
    }
    Cow::Owned(
        reports
            .iter()
            .filter(|report| provider_filter.matches_report(report))
            .cloned()
            .collect(),
    )
}

fn quota_watch_available_report_lines(header: &str) -> Option<usize> {
    let terminal_height = terminal_height_lines()?;
    let reserved = header.lines().count().saturating_add(2);
    Some(terminal_height.saturating_sub(reserved))
}

fn quota_watch_tui_fallback_message(err: &anyhow::Error) -> String {
    format!(
        "prodex quota TUI unavailable, falling back to plain watch: {}",
        redaction_redact_secret_like_text(&format!("{err:#}"))
    )
}

fn start_all_quota_watch_refresh(
    refresh: &mut AllQuotaWatchRefresh,
    paths: &AppPaths,
    base_url: Option<&str>,
    auth_filter: &QuotaAuthFilter,
    provider_filter: QuotaProviderFilter,
) -> bool {
    let paths = paths.clone();
    let base_url = base_url.map(str::to_string);
    let auth_filter = auth_filter.clone();
    refresh.try_start(
        QUOTA_REFRESH_WORKER,
        move || {
            load_all_quota_watch_snapshot(
                &paths,
                base_url.as_deref(),
                &auth_filter,
                provider_filter,
            )
        },
        AllQuotaWatchSnapshot::Error {
            updated: quota_watch_updated_at(),
            message: "quota refresh failed unexpectedly".to_string(),
        },
    )
}

fn quota_watch_updated_at() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn load_all_quota_watch_snapshot(
    paths: &AppPaths,
    base_url: Option<&str>,
    auth_filter: &QuotaAuthFilter,
    provider_filter: QuotaProviderFilter,
) -> AllQuotaWatchSnapshot {
    collect_all_quota_watch_snapshot(
        &quota_watch_updated_at(),
        AppState::load(paths).map_err(|err| err.to_string()),
        base_url,
        auth_filter,
        provider_filter,
    )
}

fn quota_watch_next_refresh_at() -> Instant {
    Instant::now() + quota_watch_refresh_duration()
}

fn all_quota_watch_next_refresh_at(
    paths: &AppPaths,
    snapshot: &AllQuotaWatchSnapshot,
    detail: bool,
    auth_filter: &QuotaAuthFilter,
    provider_filter: QuotaProviderFilter,
) -> Instant {
    let interval = quota_watch_refresh_duration();
    maybe_save_all_quota_watch_runtime_usage_cache(
        paths,
        snapshot,
        detail,
        auth_filter,
        provider_filter,
        interval,
    );
    Instant::now() + interval
}

fn maybe_save_all_quota_watch_runtime_usage_cache(
    paths: &AppPaths,
    snapshot: &AllQuotaWatchSnapshot,
    detail: bool,
    auth_filter: &QuotaAuthFilter,
    provider_filter: QuotaProviderFilter,
    refresh_interval: Duration,
) {
    if !quota_watch_runtime_usage_cache_enabled(detail, auth_filter, provider_filter) {
        return;
    }
    if let AllQuotaWatchSnapshot::Reports { reports, .. } = snapshot {
        save_quota_watch_runtime_usage_cache(paths, reports, refresh_interval);
    }
}

fn quota_watch_runtime_usage_cache_enabled(
    detail: bool,
    auth_filter: &QuotaAuthFilter,
    provider_filter: QuotaProviderFilter,
) -> bool {
    detail
        && matches!(auth_filter, QuotaAuthFilter::All)
        && matches!(
            provider_filter,
            QuotaProviderFilter::All | QuotaProviderFilter::OpenAi
        )
}

fn quota_watch_refresh_duration() -> Duration {
    Duration::from_secs(5)
}

fn quota_watch_max_scroll_offset(
    snapshot: &AllQuotaWatchSnapshot,
    detail: bool,
    provider_filter: QuotaProviderFilter,
    sort: QuotaReportSort,
) -> usize {
    match snapshot {
        AllQuotaWatchSnapshot::Reports { reports, .. } => {
            quota_watch_max_scroll_offset_for_reports(reports, detail, provider_filter, sort)
        }
        _ => 0,
    }
}

fn quota_watch_max_scroll_offset_for_reports(
    reports: &[QuotaReport],
    detail: bool,
    provider_filter: QuotaProviderFilter,
    sort: QuotaReportSort,
) -> usize {
    quota_watch_max_scroll_offset_for_reports_with_layout(
        reports,
        detail,
        provider_filter,
        sort,
        quota_watch_available_report_lines(""),
        current_cli_width(),
    )
}

fn quota_watch_max_scroll_offset_for_reports_with_layout(
    reports: &[QuotaReport],
    detail: bool,
    provider_filter: QuotaProviderFilter,
    sort: QuotaReportSort,
    max_lines: Option<usize>,
    total_width: usize,
) -> usize {
    let filtered_reports = filter_quota_reports_by_provider(reports, provider_filter);
    if filtered_reports.is_empty() {
        return 0;
    }
    for scroll_offset in 0..filtered_reports.len() {
        let window = render_quota_reports_window_with_sort(
            &filtered_reports,
            detail,
            max_lines,
            total_width,
            scroll_offset,
            true,
            sort,
        );
        if window.hidden_after == 0 {
            return window.start_profile;
        }
    }
    filtered_reports.len().saturating_sub(1)
}

fn merge_all_quota_watch_snapshot(
    previous: &AllQuotaWatchSnapshot,
    next: AllQuotaWatchSnapshot,
) -> AllQuotaWatchSnapshot {
    match (previous, next) {
        (AllQuotaWatchSnapshot::Reports { .. }, AllQuotaWatchSnapshot::Error { .. }) => {
            previous.clone()
        }
        (
            AllQuotaWatchSnapshot::Reports {
                reports: previous_reports,
                ..
            },
            AllQuotaWatchSnapshot::Reports {
                updated,
                mut reports,
            },
        ) => {
            preserve_previous_successful_quota_reports(previous_reports, &mut reports);
            AllQuotaWatchSnapshot::Reports { updated, reports }
        }
        (_, next) => next,
    }
}

fn quota_watch_snapshot_with_auth_backoff<'a>(
    snapshot: &'a AllQuotaWatchSnapshot,
    auth_backoff_profiles: &std::collections::BTreeSet<String>,
) -> Cow<'a, AllQuotaWatchSnapshot> {
    if auth_backoff_profiles.is_empty() {
        return Cow::Borrowed(snapshot);
    }
    let AllQuotaWatchSnapshot::Reports { updated, reports } = snapshot else {
        return Cow::Borrowed(snapshot);
    };
    let mut overlaid_reports = None;
    for (index, report) in reports.iter().enumerate() {
        if report.result.is_err() && auth_backoff_profiles.contains(&report.name) {
            let reports = overlaid_reports.get_or_insert_with(|| reports.clone());
            reports[index].result = Err(format!(
                "unauthorized: runtime saw token invalidated for {}; run `prodex login {}` again",
                report.name, report.name
            ));
        }
    }
    match overlaid_reports {
        Some(reports) => Cow::Owned(AllQuotaWatchSnapshot::Reports {
            updated: updated.clone(),
            reports,
        }),
        None => Cow::Borrowed(snapshot),
    }
}

fn preserve_previous_successful_quota_reports(
    previous_reports: &[QuotaReport],
    reports: &mut [QuotaReport],
) {
    for report in reports {
        let Err(error) = &report.result else {
            continue;
        };
        if prodex_quota::quota_error_auth_failure(error, true) {
            continue;
        }
        if let Some(previous) = previous_reports.iter().find(|previous| {
            previous.name == report.name
                && previous.result.is_ok()
                && previous.auth.label == report.auth.label
        }) {
            *report = previous.clone();
        }
    }
}

fn apply_quota_watch_command(
    command: QuotaWatchCommand,
    scroll_offset: usize,
    max_scroll_offset: usize,
) -> QuotaWatchCommandOutcome {
    match command {
        QuotaWatchCommand::Up => {
            QuotaWatchCommandOutcome::Continue(scroll_offset.saturating_sub(1))
        }
        QuotaWatchCommand::Down => QuotaWatchCommandOutcome::Continue(
            scroll_offset + usize::from(scroll_offset < max_scroll_offset),
        ),
        QuotaWatchCommand::Sort => QuotaWatchCommandOutcome::Sort,
        QuotaWatchCommand::Filter => QuotaWatchCommandOutcome::Filter,
        QuotaWatchCommand::Update => QuotaWatchCommandOutcome::Update,
        QuotaWatchCommand::Quit => QuotaWatchCommandOutcome::Quit,
    }
}

#[cfg(test)]
mod tests {
    include!("../../tests/src/quota_support/watch_unit.rs");
    include!("../../tests/src/quota_support/watch_refresh_unit.rs");
    include!("../../tests/src/quota_support/watch_tui_frame_unit.rs");
    include!("../../tests/src/quota_support/watch_tui_table_unit.rs");
}
