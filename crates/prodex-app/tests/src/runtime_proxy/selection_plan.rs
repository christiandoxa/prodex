use super::*;
use prodex_quota::{UsageResponse, UsageWindow, WindowPair};
use prodex_runtime_quota::{RuntimeRouteSelectionEntry, RuntimeSelectionProfileEntry};
use prodex_runtime_state::RuntimeQuotaWindowStatus;
use prodex_shared_types::RuntimeProfileProbeCacheEntry;
use prodex_state::ProfileProvider;

#[test]
fn probe_plan_queues_cold_profiles_for_background_refresh() {
    let now = Local::now().timestamp();
    let state = RuntimeRouteSelectionCatalog {
        current_profile: "main".to_string(),
        include_code_review: false,
        upstream_base_url: "https://chatgpt.com/backend-api".to_string(),
        entries: vec![
            selection_entry(
                "main",
                SelectionEntryFixture {
                    cached_probe_entry: Some(RuntimeProfileProbeCacheEntry {
                        checked_at: now,
                        auth: quota_compatible_auth(),
                        result: Ok(test_usage_with_main_windows(80, 300, 80, 86_400)),
                    }),
                    auth_failure_active: true,
                    ..SelectionEntryFixture::default()
                },
            ),
            selection_entry("second", SelectionEntryFixture::default()),
        ],
    };

    let plan = build_runtime_response_probe_plan(
        &state,
        &BTreeSet::new(),
        RuntimeRouteKind::Responses,
        None,
        now,
    );

    assert_eq!(
        plan.cold_start_probe_jobs
            .iter()
            .map(|job| job.name.as_str())
            .collect::<Vec<_>>(),
        vec!["second"]
    );
}

#[test]
fn probe_plan_orders_usable_quota_before_missing_facts_and_preserves_source_ties() {
    let now = 1_000;
    for (current, remaining, expected) in [
        (
            "alpha",
            [None, Some(70), Some(90)],
            ["gamma", "beta", "alpha"],
        ),
        (
            "gamma",
            [Some(50), Some(50), Some(50)],
            ["gamma", "alpha", "beta"],
        ),
    ] {
        let entries = ["alpha", "beta", "gamma"]
            .into_iter()
            .zip(remaining)
            .map(|(name, remaining)| {
                selection_entry(
                    name,
                    SelectionEntryFixture {
                        cached_usage_snapshot: remaining.map(|remaining| {
                            RuntimeProfileUsageSnapshot {
                                checked_at: now,
                                plan_type: None,
                                five_hour_status: RuntimeQuotaWindowStatus::Ready,
                                five_hour_remaining_percent: remaining,
                                five_hour_reset_at: now + 300,
                                weekly_status: RuntimeQuotaWindowStatus::Ready,
                                weekly_remaining_percent: remaining,
                                weekly_reset_at: now + 86_400,
                            }
                        }),
                        ..SelectionEntryFixture::default()
                    },
                )
            })
            .collect();
        let state = RuntimeRouteSelectionCatalog {
            current_profile: current.to_string(),
            include_code_review: false,
            upstream_base_url: "https://example.com/backend-api".to_string(),
            entries,
        };
        let plan = build_runtime_response_probe_plan(
            &state,
            &BTreeSet::new(),
            RuntimeRouteKind::Responses,
            None,
            now,
        );
        assert_eq!(
            plan.cold_start_probe_jobs
                .iter()
                .map(|job| job.name.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            plan.reports
                .iter()
                .map(|report| report.order_index)
                .collect::<Vec<_>>(),
            [0, 1, 2]
        );
    }
}

#[test]
fn probe_plan_does_not_refresh_authoritatively_exhausted_responses_snapshot() {
    let now = Local::now().timestamp();
    let state = RuntimeRouteSelectionCatalog {
        current_profile: "main".to_string(),
        include_code_review: false,
        upstream_base_url: "https://chatgpt.com/backend-api".to_string(),
        entries: vec![selection_entry(
            "main",
            SelectionEntryFixture {
                cached_usage_snapshot: Some(RuntimeProfileUsageSnapshot {
                    checked_at: now,
                    plan_type: None,
                    five_hour_status: RuntimeQuotaWindowStatus::Exhausted,
                    five_hour_remaining_percent: 0,
                    five_hour_reset_at: now + 300,
                    weekly_status: RuntimeQuotaWindowStatus::Ready,
                    weekly_remaining_percent: 80,
                    weekly_reset_at: now + 86_400,
                }),
                ..SelectionEntryFixture::default()
            },
        )],
    };

    let plan = build_runtime_response_probe_plan(
        &state,
        &BTreeSet::new(),
        RuntimeRouteKind::Responses,
        None,
        now,
    );

    assert!(
        plan.cold_start_probe_jobs.is_empty(),
        "an authoritative zero-quota snapshot must not race a same-request background probe"
    );
    assert!(
        plan.ready_candidates.is_empty(),
        "an authoritative exhausted snapshot must not become a ready candidate"
    );
}

#[test]
fn candidate_plan_reuses_supplied_ready_candidates_without_rebuilding() {
    let state = RuntimeRouteSelectionCatalog {
        current_profile: "main".to_string(),
        include_code_review: false,
        upstream_base_url: "https://chatgpt.com/backend-api".to_string(),
        entries: vec![
            selection_entry(
                "main",
                SelectionEntryFixture {
                    cached_probe_entry: Some(RuntimeProfileProbeCacheEntry {
                        checked_at: 0,
                        auth: quota_compatible_auth(),
                        result: Ok(test_usage_with_unbounded_main_windows(90, 95)),
                    }),
                    ..SelectionEntryFixture::default()
                },
            ),
            selection_entry("second", SelectionEntryFixture::default()),
        ],
    };
    // State-derived report planning would find `main`; execution planning must preserve this
    // already-prepared ready list instead.
    let ready_candidates = vec![ReadyProfileCandidate {
        name: "second".to_string(),
        usage: test_usage_with_unbounded_main_windows(74, 82),
        order_index: 41,
        preferred: false,
        provider_priority: 7,
        quota_source: RuntimeQuotaSource::PersistedSnapshot,
    }];

    let plan = build_runtime_response_candidate_execution_plan(
        &state,
        &BTreeSet::new(),
        RuntimeRouteKind::Responses,
        3,
        ready_candidates,
        None,
        RuntimeResponseCandidateExecutionOptions {
            prompt_cache_key: None,
            prompt_cache_owner_profile: None,
            jitter_for: |_| 0,
        },
    )
    .expect("kernel candidate plan should be valid");

    assert_eq!(
        plan.ready_candidates
            .iter()
            .map(|candidate| candidate.name.as_str())
            .collect::<Vec<_>>(),
        vec!["second"]
    );
    assert_eq!(plan.ready_candidates[0].order_index, 0);
    assert_eq!(
        plan.ready_candidates[0].quota_source,
        RuntimeQuotaSource::PersistedSnapshot
    );
    assert_eq!(
        plan.ready_candidates[0]
            .quota_summary
            .five_hour
            .remaining_percent,
        74
    );
    assert_eq!(
        plan.fallback_candidates
            .iter()
            .map(|candidate| candidate.name.as_str())
            .collect::<Vec<_>>(),
        vec!["second"]
    );
}

#[test]
fn candidate_plan_excludes_failed_profiles_from_ready_and_fallback_candidates() {
    let state = RuntimeRouteSelectionCatalog {
        current_profile: "alpha".to_string(),
        include_code_review: false,
        upstream_base_url: "https://chatgpt.com/backend-api".to_string(),
        entries: vec![
            selection_entry("alpha", SelectionEntryFixture::default()),
            selection_entry("beta", SelectionEntryFixture::default()),
        ],
    };
    let ready_candidates = vec![
        ReadyProfileCandidate {
            name: "alpha".to_string(),
            usage: test_usage_with_unbounded_main_windows(90, 95),
            order_index: 0,
            preferred: false,
            provider_priority: 0,
            quota_source: RuntimeQuotaSource::LiveProbe,
        },
        ReadyProfileCandidate {
            name: "beta".to_string(),
            usage: test_usage_with_unbounded_main_windows(88, 94),
            order_index: 1,
            preferred: false,
            provider_priority: 0,
            quota_source: RuntimeQuotaSource::LiveProbe,
        },
    ];

    let plan = build_runtime_response_candidate_execution_plan(
        &state,
        &BTreeSet::from(["alpha".to_string()]),
        RuntimeRouteKind::Responses,
        3,
        ready_candidates,
        None,
        RuntimeResponseCandidateExecutionOptions {
            prompt_cache_key: None,
            prompt_cache_owner_profile: None,
            jitter_for: |_| 0,
        },
    )
    .expect("kernel candidate plan should be valid");

    assert_eq!(
        plan.ready_candidates
            .iter()
            .map(|candidate| candidate.name.as_str())
            .collect::<Vec<_>>(),
        vec!["beta"]
    );
    assert_eq!(
        plan.fallback_candidates
            .iter()
            .map(|candidate| candidate.name.as_str())
            .collect::<Vec<_>>(),
        vec!["beta"]
    );
}

#[derive(Default)]
struct SelectionEntryFixture {
    cached_probe_entry: Option<RuntimeProfileProbeCacheEntry>,
    cached_usage_snapshot: Option<RuntimeProfileUsageSnapshot>,
    auth_failure_active: bool,
    in_selection_backoff: bool,
    backoff_sort_key: (usize, i64, i64, i64),
    inflight_count: usize,
    health_sort_key: u32,
}

fn selection_entry(name: &str, fixture: SelectionEntryFixture) -> RuntimeRouteSelectionEntry {
    RuntimeRouteSelectionEntry {
        profile: RuntimeSelectionProfileEntry {
            name: name.to_string(),
            codex_home: PathBuf::from(format!("/tmp/{name}")),
            provider: ProfileProvider::Openai,
            last_run_selected_at: None,
        },
        cached_auth_summary: Some(quota_compatible_auth()),
        cached_probe_entry: fixture.cached_probe_entry,
        cached_usage_snapshot: fixture.cached_usage_snapshot,
        auth_failure_active: fixture.auth_failure_active,
        in_selection_backoff: fixture.in_selection_backoff,
        backoff_sort_key: fixture.backoff_sort_key,
        inflight_count: fixture.inflight_count,
        health_sort_key: fixture.health_sort_key,
    }
}

fn quota_compatible_auth() -> AuthSummary {
    AuthSummary {
        label: "chatgpt".to_string(),
        quota_compatible: true,
    }
}

fn test_usage_with_main_windows(
    five_hour_remaining: i64,
    five_hour_reset_offset_seconds: i64,
    weekly_remaining: i64,
    weekly_reset_offset_seconds: i64,
) -> UsageResponse {
    let now = Local::now().timestamp();
    UsageResponse {
        email: None,
        plan_type: None,
        rate_limit: Some(WindowPair {
            allowed: None,
            limit_reached: None,
            extra: std::collections::BTreeMap::new(),
            primary_window: Some(UsageWindow {
                used_percent: Some((100 - five_hour_remaining).clamp(0, 100)),
                reset_at: Some(now + five_hour_reset_offset_seconds),
                limit_window_seconds: Some(18_000),
            }),
            secondary_window: Some(UsageWindow {
                used_percent: Some((100 - weekly_remaining).clamp(0, 100)),
                reset_at: Some(now + weekly_reset_offset_seconds),
                limit_window_seconds: Some(604_800),
            }),
        }),
        code_review_rate_limit: None,
        rate_limit_reset_credits: None,
        additional_rate_limits: Vec::new(),
    }
}

fn test_usage_with_unbounded_main_windows(
    five_hour_remaining: i64,
    weekly_remaining: i64,
) -> UsageResponse {
    UsageResponse {
        email: None,
        plan_type: None,
        rate_limit: Some(WindowPair {
            allowed: None,
            limit_reached: None,
            extra: std::collections::BTreeMap::new(),
            primary_window: Some(UsageWindow {
                used_percent: Some((100 - five_hour_remaining).clamp(0, 100)),
                reset_at: Some(i64::MAX),
                limit_window_seconds: Some(18_000),
            }),
            secondary_window: Some(UsageWindow {
                used_percent: Some((100 - weekly_remaining).clamp(0, 100)),
                reset_at: Some(i64::MAX),
                limit_window_seconds: Some(604_800),
            }),
        }),
        code_review_rate_limit: None,
        rate_limit_reset_credits: None,
        additional_rate_limits: Vec::new(),
    }
}
