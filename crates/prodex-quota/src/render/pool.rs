use super::*;

/// One already-classified quota window supplied to pool aggregation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaPoolWindowInput {
    pub remaining_percent: i64,
    /// `i64::MAX` means the window has no known reset.
    pub reset_at: i64,
}

/// Per-profile status inputs after host data has been normalized into quota windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusQuotaProfileInput {
    pub quota_compatible: bool,
    pub report_succeeded: bool,
    pub cached_snapshot_usable: bool,
    pub report_five_hour: Option<QuotaPoolWindowInput>,
    pub report_weekly: Option<QuotaPoolWindowInput>,
    pub cached_five_hour: Option<QuotaPoolWindowInput>,
    pub cached_weekly: Option<QuotaPoolWindowInput>,
}

/// Aggregated data for one status quota window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatusQuotaWindowAggregation {
    pub profiles: usize,
    pub total_remaining: i64,
    pub earliest_reset_at: Option<i64>,
}

/// Aggregated quota windows and source counts for Info and status reports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatusQuotaSummary {
    pub compatible_profiles: usize,
    pub unavailable_profiles: usize,
    pub live_profiles: usize,
    pub snapshot_profiles: usize,
    pub five_hour: StatusQuotaWindowAggregation,
    pub weekly: StatusQuotaWindowAggregation,
}
impl StatusQuotaWindowAggregation {
    fn record(&mut self, window: QuotaPoolWindowInput) {
        self.profiles += 1;
        self.total_remaining = self
            .total_remaining
            .saturating_add(window.remaining_percent);
        if window.reset_at != i64::MAX {
            self.earliest_reset_at = Some(
                self.earliest_reset_at
                    .map_or(window.reset_at, |current| current.min(window.reset_at)),
            );
        }
    }
}

pub fn status_quota_summary_batch(
    inputs: &[StatusQuotaProfileInput],
) -> anyhow::Result<StatusQuotaSummary> {
    let mut summary = StatusQuotaSummary::default();
    for input in inputs {
        let windows = [
            input.report_five_hour,
            input.report_weekly,
            input.cached_five_hour,
            input.cached_weekly,
        ];
        anyhow::ensure!(
            windows
                .into_iter()
                .flatten()
                .all(|window| window.remaining_percent >= 0),
            "status quota window has negative remaining capacity"
        );
        if !input.quota_compatible {
            continue;
        }
        summary.compatible_profiles += 1;
        let (five_hour, weekly) = if input.report_succeeded {
            (input.report_five_hour, input.report_weekly)
        } else if input.cached_snapshot_usable {
            (input.cached_five_hour, input.cached_weekly)
        } else {
            (None, None)
        };
        if five_hour.is_none() && weekly.is_none() {
            summary.unavailable_profiles += 1;
            continue;
        }
        if input.report_succeeded {
            summary.live_profiles += 1;
        } else {
            summary.snapshot_profiles += 1;
        }
        if let Some(window) = five_hour {
            summary.five_hour.record(window);
        }
        if let Some(window) = weekly {
            summary.weekly.record(window);
        }
    }
    Ok(summary)
}

#[derive(Debug, Default, Clone, Copy)]
struct PoolWindow {
    all: StatusQuotaWindowAggregation,
    ready: StatusQuotaWindowAggregation,
}

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct QuotaPoolAggregate {
    total_profiles: usize,
    available_profiles: usize,
    profiles_with_data: usize,
    ready_profiles_with_data: usize,
    five_hour: PoolWindow,
    weekly: PoolWindow,
    main_profiles_with_data: usize,
    main_pool_remaining: i64,
    earliest_main_reset_at: Option<i64>,
    last_updated_at: Option<i64>,
}

pub(super) fn collect_quota_pool_aggregate(reports: &[QuotaReport]) -> QuotaPoolAggregate {
    let mut aggregate = QuotaPoolAggregate {
        total_profiles: reports.len(),
        ..QuotaPoolAggregate::default()
    };
    let mut main_quota_rows = Vec::new();

    for report in reports {
        aggregate.last_updated_at = Some(
            aggregate
                .last_updated_at
                .map_or(report.fetched_at, |current| current.max(report.fetched_at)),
        );
        let Ok(snapshot) = &report.result else {
            continue;
        };
        let available = provider_quota_snapshot_is_available(snapshot);
        aggregate.available_profiles += usize::from(available);
        match snapshot {
            ProviderQuotaSnapshot::OpenAi(usage) => {
                let five_hour = required_main_window_snapshot(usage, "5h");
                let weekly = required_main_window_snapshot(usage, "weekly");
                if five_hour.is_none() && weekly.is_none() {
                    continue;
                }
                aggregate.profiles_with_data += 1;
                aggregate.ready_profiles_with_data += usize::from(available);
                for (window, totals) in [
                    (five_hour, &mut aggregate.five_hour),
                    (weekly, &mut aggregate.weekly),
                ] {
                    if let Some(window) = window {
                        let window = QuotaPoolWindowInput {
                            remaining_percent: window.remaining_percent,
                            reset_at: window.reset_at,
                        };
                        totals.all.record(window);
                        if available {
                            totals.ready.record(window);
                        }
                    }
                }
            }
            ProviderQuotaSnapshot::Gemini(info) => {
                main_quota_rows.push(prodex_mojo_core::quota::MainQuotaAggregationInput {
                    remaining_percent: super::gemini_main_remaining_percent(info),
                    reset_at: gemini_reset_epoch(info),
                });
            }
            ProviderQuotaSnapshot::Copilot(info) => {
                main_quota_rows.push(prodex_mojo_core::quota::MainQuotaAggregationInput {
                    remaining_percent: copilot_main_remaining_percent(info),
                    reset_at: copilot_reset_epoch(info),
                });
            }
            ProviderQuotaSnapshot::External(_) => {}
        }
    }

    let main = prodex_mojo_core::quota::main_quota_aggregate_batch(&main_quota_rows)
        .expect("Mojo main quota aggregation rejected normalized rows");
    aggregate.main_profiles_with_data = main.profiles_with_data;
    aggregate.main_pool_remaining = main.pool_remaining;
    aggregate.earliest_main_reset_at = main.earliest_reset_at;
    aggregate
}

fn provider_quota_snapshot_is_available(snapshot: &ProviderQuotaSnapshot) -> bool {
    match snapshot {
        ProviderQuotaSnapshot::OpenAi(usage) => openai_quota_has_ready_limit(usage),
        ProviderQuotaSnapshot::Copilot(info) => copilot_quota_is_ready(info),
        ProviderQuotaSnapshot::Gemini(info) => gemini_quota_is_ready(info),
        ProviderQuotaSnapshot::External(info) => info.available.unwrap_or(false),
    }
}

pub fn quota_pool_summary_fields(reports: &[QuotaReport]) -> Vec<(String, String)> {
    quota_pool_summary_fields_for_aggregate(&collect_quota_pool_aggregate(reports))
}

fn quota_pool_summary_fields_for_aggregate(
    aggregate: &QuotaPoolAggregate,
) -> Vec<(String, String)> {
    let mut fields = vec![
        (
            "Available".to_string(),
            format!(
                "{}/{} profile",
                aggregate.available_profiles, aggregate.total_profiles
            ),
        ),
        (
            "Last Updated".to_string(),
            format_quota_snapshot_time(aggregate.last_updated_at),
        ),
    ];
    if aggregate.profiles_with_data > 0 {
        fields.push((
            "Usable now".to_owned(),
            format_ready_pool_remaining(
                aggregate.five_hour.ready.total_remaining,
                aggregate.weekly.ready.total_remaining,
                aggregate.ready_profiles_with_data,
                aggregate.five_hour.ready.profiles,
                aggregate.weekly.ready.profiles,
            ),
        ));
    } else if aggregate.main_profiles_with_data > 0 {
        fields.push((
            "Remaining pool".to_owned(),
            format_info_pool_remaining(
                aggregate.main_pool_remaining,
                aggregate.main_profiles_with_data,
                aggregate.earliest_main_reset_at,
            ),
        ));
        return fields;
    }
    for (label, window) in [
        ("5h remaining pool", aggregate.five_hour.all),
        ("Weekly remaining pool", aggregate.weekly.all),
    ] {
        fields.push((
            label.to_owned(),
            format_info_pool_remaining(
                window.total_remaining,
                window.profiles,
                window.earliest_reset_at,
            ),
        ));
    }
    fields
}

fn format_ready_pool_remaining(
    five_hour_remaining: i64,
    weekly_remaining: i64,
    ready_profiles: usize,
    five_hour_profiles: usize,
    weekly_profiles: usize,
) -> String {
    prodex_mojo_core::quota::quota_ready_pool_remaining(
        five_hour_remaining,
        weekly_remaining,
        ready_profiles,
        five_hour_profiles,
        weekly_profiles,
    )
    .expect("Mojo ready quota-pool rendering returned invalid output")
}

pub fn format_info_pool_remaining(
    total_remaining: i64,
    profiles_with_data: usize,
    earliest_reset_at: Option<i64>,
) -> String {
    let reset = earliest_reset_at.map(|reset_at| format_precise_reset_time(Some(reset_at)));
    prodex_mojo_core::quota::quota_info_pool_remaining(
        total_remaining,
        profiles_with_data,
        reset.as_deref(),
    )
    .expect("Mojo quota-pool remaining rendering returned invalid output")
}

#[cfg(test)]
mod overview_tests {
    use super::*;
    use crate::AuthSummary;

    fn report(fetched_at: i64, result: Result<ProviderQuotaSnapshot, String>) -> QuotaReport {
        QuotaReport {
            name: format!("quota-overview-{fetched_at}"),
            active: false,
            auth: AuthSummary {
                label: "external".to_string(),
                quota_compatible: true,
            },
            workspace_id: None,
            workspace_name: None,
            result,
            fetched_at,
        }
    }

    fn external(available: bool) -> ProviderQuotaSnapshot {
        ProviderQuotaSnapshot::External(ExternalQuotaInfo {
            provider: "test".into(),
            account: None,
            plan: None,
            status: "ok".into(),
            main: "unknown".into(),
            reset: None,
            available: Some(available),
            details: Vec::new(),
        })
    }

    #[test]
    fn quota_pool_report_overview_counts_available_reports_and_includes_failed_timestamps() {
        let reports = [
            report(5, Ok(external(true))),
            report(20, Ok(external(false))),
            report(100, Err("unavailable".into())),
            report(-20, Ok(external(true))),
        ];
        let aggregate = collect_quota_pool_aggregate(&reports);
        assert_eq!(aggregate.total_profiles, 4);
        assert_eq!(aggregate.available_profiles, 2);
        assert_eq!(aggregate.last_updated_at, Some(100));
        assert_eq!(aggregate.profiles_with_data, 0);
        assert_eq!(aggregate.main_profiles_with_data, 0);

        let no_reports = collect_quota_pool_aggregate(&[]);
        assert_eq!(no_reports.total_profiles, 0);
        assert_eq!(no_reports.available_profiles, 0);
        assert_eq!(no_reports.last_updated_at, None);

        let only_failed = collect_quota_pool_aggregate(&[report(i64::MIN, Err("offline".into()))]);
        assert_eq!(only_failed.total_profiles, 1);
        assert_eq!(only_failed.available_profiles, 0);
        assert_eq!(only_failed.last_updated_at, Some(i64::MIN));
    }
}
