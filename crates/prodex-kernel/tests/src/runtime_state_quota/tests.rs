use super::*;

#[test]
fn quota_summary_log_formatter_preserves_extremes_and_rejects_invalid_labels() {
    assert_eq!(
        format_quota_summary_log_fields(QuotaSummaryLogFields {
            pressure_band: "quota_unknown",
            five_hour_status: "critical",
            five_hour_remaining: i64::MIN,
            five_hour_reset_at: i64::MAX,
            weekly_status: "exhausted",
            weekly_remaining: 0,
            weekly_reset_at: -1,
        })
        .unwrap(),
        "quota_band=quota_unknown five_hour_status=critical five_hour_remaining=-9223372036854775808 five_hour_reset_at=9223372036854775807 weekly_status=exhausted weekly_remaining=0 weekly_reset_at=-1",
    );

    let too_long = "z".repeat(65);
    assert_eq!(
        format_quota_summary_log_fields(QuotaSummaryLogFields {
            pressure_band: &too_long,
            five_hour_status: "critical",
            five_hour_remaining: 10,
            five_hour_reset_at: 20,
            weekly_status: "ready",
            weekly_remaining: 30,
            weekly_reset_at: 40,
        }),
        Err(KernelError::InvalidInput)
    );
    assert_eq!(
        format_quota_summary_log_fields(QuotaSummaryLogFields {
            pressure_band: "quota_ready",
            five_hour_status: "",
            five_hour_remaining: 10,
            five_hour_reset_at: 20,
            weekly_status: "ready",
            weekly_remaining: 30,
            weekly_reset_at: 40,
        }),
        Err(KernelError::InvalidInput)
    );
}

#[test]
fn usage_snapshot_retention_observes_cutoff_and_saturating_boundaries() {
    for (present, checked_at, now, retention, expected) in [
        (true, 130, 250, 120, true),
        (true, 129, 250, 120, false),
        (false, 200, 250, 120, false),
        (true, i64::MIN, i64::MIN, i64::MAX, true),
        (true, i64::MAX - 1, i64::MAX, -1, false),
        (true, i64::MAX, i64::MAX, -1, true),
    ] {
        assert_eq!(
            usage_snapshot_should_retain(present, checked_at, now, retention),
            Ok(expected),
        );
    }
}

fn snapshot_fact() -> RuntimeQuotaSnapshotCompareFacts {
    RuntimeQuotaSnapshotCompareFacts {
        previous_present: true,
        previous_five_hour_remaining: 100,
        previous_five_hour_reset_at: i64::MIN,
        previous_weekly_remaining: 0,
        previous_weekly_reset_at: i64::MAX,
        next_five_hour_remaining: 100,
        next_five_hour_reset_at: i64::MIN,
        next_weekly_remaining: 0,
        next_weekly_reset_at: i64::MAX,
        five_hour_status_equal: true,
        weekly_status_equal: true,
        plan_type_equal: true,
        previous_checked_at: 100,
        now: 110,
        touch_interval_seconds: 60,
    }
}

#[test]
fn quota_snapshot_compare_detects_individual_differences_and_stale_touches() {
    let initial = snapshot_fact();
    assert_eq!(
        snapshot_compare_plan(initial, true),
        Ok(RuntimeQuotaSnapshotComparePlan {
            materially_matches: true,
            should_persist: false,
        }),
    );
    let mut stale = initial;
    stale.now = 161;
    assert_eq!(
        snapshot_compare_plan(stale, true),
        Ok(RuntimeQuotaSnapshotComparePlan {
            materially_matches: true,
            should_persist: true,
        }),
    );
    let mut missing = initial;
    missing.previous_present = false;
    assert_eq!(
        snapshot_compare_plan(missing, true),
        Ok(RuntimeQuotaSnapshotComparePlan {
            materially_matches: false,
            should_persist: true,
        }),
    );
    for mutate in [
        |f: &mut RuntimeQuotaSnapshotCompareFacts| f.next_five_hour_remaining = 99,
        |f: &mut RuntimeQuotaSnapshotCompareFacts| f.next_five_hour_reset_at += 1,
        |f: &mut RuntimeQuotaSnapshotCompareFacts| f.next_weekly_remaining = 1,
        |f: &mut RuntimeQuotaSnapshotCompareFacts| f.next_weekly_reset_at -= 1,
        |f: &mut RuntimeQuotaSnapshotCompareFacts| f.five_hour_status_equal = false,
        |f: &mut RuntimeQuotaSnapshotCompareFacts| f.weekly_status_equal = false,
        |f: &mut RuntimeQuotaSnapshotCompareFacts| f.plan_type_equal = false,
    ] {
        let mut changed = initial;
        mutate(&mut changed);
        assert_eq!(
            snapshot_compare_plan(changed, true),
            Ok(RuntimeQuotaSnapshotComparePlan {
                materially_matches: false,
                should_persist: true,
            }),
        );
    }
    assert_eq!(
        snapshot_compare_plan(stale, false),
        Ok(RuntimeQuotaSnapshotComparePlan {
            materially_matches: true,
            should_persist: false,
        }),
    );
    let mut saturated = initial;
    saturated.previous_checked_at = i64::MIN;
    saturated.now = i64::MAX;
    saturated.touch_interval_seconds = i64::MAX;
    assert!(
        !snapshot_compare_plan(saturated, true)
            .unwrap()
            .should_persist
    );
}

#[test]
fn startup_probe_batch_retains_order_and_warm_budget() {
    let input = [
        StartupProbeRefreshObservation {
            probe_fresh: true,
            snapshot_usable: false,
        },
        StartupProbeRefreshObservation {
            probe_fresh: false,
            snapshot_usable: true,
        },
        StartupProbeRefreshObservation {
            probe_fresh: false,
            snapshot_usable: false,
        },
        StartupProbeRefreshObservation {
            probe_fresh: false,
            snapshot_usable: false,
        },
        StartupProbeRefreshObservation {
            probe_fresh: false,
            snapshot_usable: false,
        },
    ];
    assert_eq!(
        startup_probe_refresh_batch(&input, 2),
        Ok(StartupProbeRefreshBatchPlan {
            selected: vec![false, false, true, true, false],
            remaining: 0,
        }),
    );
    assert_eq!(
        startup_probe_refresh_batch(&input, 0),
        Ok(StartupProbeRefreshBatchPlan {
            selected: vec![false; 5],
            remaining: 0,
        }),
    );
    assert_eq!(
        startup_probe_refresh_batch(&[], 10),
        Ok(StartupProbeRefreshBatchPlan {
            selected: Vec::new(),
            remaining: 10,
        }),
    );
    let mut many = vec![
        StartupProbeRefreshObservation {
            probe_fresh: true,
            snapshot_usable: true
        };
        65_536
    ];
    many[65_534] = StartupProbeRefreshObservation {
        probe_fresh: false,
        snapshot_usable: false,
    };
    many[65_535] = many[65_534];
    let plan = startup_probe_refresh_batch(&many, 1).unwrap();
    assert_eq!(plan.selected.len(), 65_536);
    assert_eq!(plan.selected.iter().filter(|flag| **flag).count(), 1);
    assert!(plan.selected[65_534]);
    assert!(!plan.selected[65_535]);
    assert_eq!(plan.remaining, 0);
    many.push(many[0]);
    assert_eq!(
        startup_probe_refresh_batch(&many, 1),
        Err(KernelError::InvalidInput)
    );
    if let Ok(oversized_budget) = usize::try_from(i64::MAX as u64 + 1) {
        assert_eq!(
            startup_probe_refresh_batch(&input, oversized_budget),
            Err(KernelError::InvalidInput),
        );
    }
}

#[test]
fn startup_probe_refresh_candidate_consumes_budget_only_when_selected() {
    for (fresh, usable, remaining, expected_selected, expected_remaining) in [
        (false, false, 0, false, 0),
        (true, false, 2, false, 2),
        (false, true, 2, false, 2),
        (false, false, 2, true, 1),
        (false, false, i64::MAX as usize, true, i64::MAX as usize - 1),
    ] {
        assert_eq!(
            startup_probe_refresh_candidate_plan(fresh, usable, remaining),
            Ok(StartupProbeRefreshCandidatePlan {
                selected: expected_selected,
                remaining: expected_remaining,
            }),
        );
    }
}

#[test]
fn runtime_state_quota_kernel_smoke() {
    assert!(timestamp_touch_should_persist(0, 11, 10).unwrap());
    assert!(usage_snapshot_should_retain(true, 130, 250, 120).unwrap());
    assert!(!usage_snapshot_should_retain(true, 129, 250, 120).unwrap());
    assert!(!usage_snapshot_should_retain(false, 200, 250, 120).unwrap());
    assert!(usage_snapshot_should_retain(true, i64::MIN, i64::MIN, i64::MAX).unwrap());
    assert_eq!(
        probe_cache_freshness(90, 100, 5, 20).unwrap(),
        ProbeCacheFreshness::StaleUsable
    );
    assert_eq!(
        snapshot_usability(true, 120, false, i64::MAX, 0, 100, 10).unwrap(),
        SnapshotUsabilityPlan {
            usable: true,
            hold_active: true,
            hold_expired: false,
        }
    );
    let plan =
        probe_usage_snapshot_apply_plan(true, true, 95, Some(110), Some(120), true, 100, 30, 10)
            .unwrap();
    assert!(!plan.snapshot_should_persist);
    assert_eq!(plan.blocking_reset_at, Some(120));
    assert_eq!(plan.retry_backoff_until, Some(120));
    assert!(plan.retry_backoff_changed);

    assert_eq!(
        cached_summary_source_plan(false, true, true).unwrap(),
        CachedQuotaSummaryPlan {
            summary: CachedQuotaSummaryKind::Snapshot,
            source: CachedQuotaSourceKind::Snapshot,
        }
    );
    assert_eq!(
        cached_model_summary_source_plan(CACHED_MODEL_RETIRED, false, true, true, true, false,)
            .unwrap(),
        CachedQuotaSummaryPlan {
            summary: CachedQuotaSummaryKind::Retired,
            source: CachedQuotaSourceKind::Snapshot,
        }
    );
    assert!(cached_model_summary_force_unknown(CACHED_MODEL_LUNA, true).unwrap());
    assert_eq!(
        unknown_window_override(false, Some(123)).unwrap(),
        Some(123)
    );
    assert_eq!(unknown_window_override(true, Some(123)).unwrap(), None);
}

#[test]
fn snapshot_usability_keeps_an_active_hold_when_another_hold_expired() {
    assert_eq!(
        snapshot_usability(true, 90, true, 120, 0, 100, 10),
        Ok(SnapshotUsabilityPlan {
            usable: true,
            hold_active: true,
            hold_expired: true,
        }),
    );
}

#[test]
fn probe_apply_keeps_retry_changes_scoped_to_blocked_quota() {
    let now = i64::MAX - 1;
    for (quota_blocked, retry_backoff_until) in [(false, None), (true, Some(i64::MAX))] {
        assert_eq!(
            probe_usage_snapshot_apply_plan(
                true,
                true,
                now,
                Some(now),
                Some(now),
                quota_blocked,
                now,
                30,
                10,
            ),
            Ok(ProbeUsageSnapshotApplyPlan {
                snapshot_should_persist: false,
                blocking_reset_at: None,
                retry_backoff_until,
                retry_backoff_changed: quota_blocked,
            }),
        );
    }
}
