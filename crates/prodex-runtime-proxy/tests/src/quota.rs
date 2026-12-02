use super::*;

fn window(remaining_percent: i64) -> RuntimeProxyQuotaWindowObservation {
    RuntimeProxyQuotaWindowObservation {
        remaining_percent,
        reset_at: 3_600,
        pressure_score: 3_600_000 / remaining_percent.max(1),
    }
}

#[test]
fn route_pressure_uses_route_specific_reserve_thresholds() {
    assert_eq!(
        runtime_proxy_quota_pressure_band_for_route(
            Some(window(9)),
            Some(window(19)),
            RuntimeRouteKind::Responses,
        ),
        RuntimeSelectionQuotaPressureBand::Thin
    );
    assert_eq!(
        runtime_proxy_quota_pressure_band_for_route(
            Some(window(9)),
            Some(window(19)),
            RuntimeRouteKind::Compact,
        ),
        RuntimeSelectionQuotaPressureBand::Healthy
    );
}

#[test]
fn persisted_summary_sort_key_preserves_window_priority_and_reverse_remaining() {
    let summary = RuntimeProxyQuotaSummary {
        five_hour: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Critical,
            remaining_percent: 12,
            reset_at: 300,
        },
        weekly: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Thin,
            remaining_percent: 40,
            reset_at: 400,
        },
        route_band: RuntimeSelectionQuotaPressureBand::Critical,
    };

    assert_eq!(
        runtime_proxy_quota_pressure_sort_key_for_route_from_summary(summary),
        (
            RuntimeSelectionQuotaPressureBand::Critical,
            2,
            1,
            2,
            std::cmp::Reverse(12),
            std::cmp::Reverse(40),
            std::cmp::Reverse(12),
            400,
            300,
        )
    );
}

#[test]
fn weekly_only_quota_is_ready_and_exhaustion_still_wins() {
    let weekly = window(80);
    assert_eq!(
        runtime_proxy_quota_pressure_band_for_route(
            None,
            Some(weekly),
            RuntimeRouteKind::Responses,
        ),
        RuntimeSelectionQuotaPressureBand::Healthy
    );

    let summary =
        runtime_proxy_quota_summary_for_route(None, Some(weekly), RuntimeRouteKind::Responses);
    assert_eq!(
        summary.five_hour.status,
        RuntimeSelectionQuotaWindowStatus::Ready
    );
    assert_eq!(summary.five_hour.remaining_percent, 100);
    assert_eq!(
        summary.route_band,
        RuntimeSelectionQuotaPressureBand::Healthy
    );

    let snapshot = runtime_proxy_usage_snapshot_from_observations_at(None, Some(weekly), 100);
    assert_eq!(
        snapshot.five_hour_status,
        RuntimeSelectionQuotaWindowStatus::Ready
    );
    assert_eq!(snapshot.five_hour_remaining_percent, 100);
    assert_eq!(
        runtime_proxy_quota_pressure_band_for_route(
            None,
            Some(window(0)),
            RuntimeRouteKind::Responses,
        ),
        RuntimeSelectionQuotaPressureBand::Exhausted
    );
}

#[test]
fn legacy_weekly_only_snapshot_is_ready() {
    let summary = runtime_proxy_quota_summary_from_usage_snapshot_at(
        RuntimeProxyUsageSnapshot {
            checked_at: 100,
            five_hour_status: RuntimeSelectionQuotaWindowStatus::Unknown,
            five_hour_remaining_percent: 0,
            five_hour_reset_at: i64::MAX,
            weekly_status: RuntimeSelectionQuotaWindowStatus::Ready,
            weekly_remaining_percent: 80,
            weekly_reset_at: 3_600,
        },
        RuntimeRouteKind::Websocket,
        200,
    );

    assert_eq!(
        summary.five_hour.status,
        RuntimeSelectionQuotaWindowStatus::Ready
    );
    assert_eq!(summary.five_hour.remaining_percent, 100);
    assert_eq!(summary.weekly.remaining_percent, 80);
    assert_eq!(
        summary.route_band,
        RuntimeSelectionQuotaPressureBand::Healthy
    );
}

#[test]
fn snapshot_hold_preserves_active_exhaustion_until_reset() {
    let snapshot = RuntimeProxyUsageSnapshot {
        checked_at: 100,
        five_hour_status: RuntimeSelectionQuotaWindowStatus::Exhausted,
        five_hour_remaining_percent: 0,
        five_hour_reset_at: 200,
        weekly_status: RuntimeSelectionQuotaWindowStatus::Ready,
        weekly_remaining_percent: 90,
        weekly_reset_at: i64::MAX,
    };

    assert!(runtime_proxy_usage_snapshot_hold_active(snapshot, 150));
    assert!(!runtime_proxy_usage_snapshot_hold_active(snapshot, 250));
    assert!(runtime_proxy_usage_snapshot_hold_expired(snapshot, 250));
}

#[test]
fn precommit_block_reason_allows_positive_five_hour_until_exhausted() {
    for remaining_percent in [5, 2, 1] {
        let summary = RuntimeProxyQuotaSummary {
            five_hour: RuntimeProxyQuotaWindowSummary {
                status: RuntimeSelectionQuotaWindowStatus::Critical,
                remaining_percent,
                reset_at: 200,
            },
            weekly: RuntimeProxyQuotaWindowSummary {
                status: RuntimeSelectionQuotaWindowStatus::Ready,
                remaining_percent: 80,
                reset_at: i64::MAX,
            },
            route_band: RuntimeSelectionQuotaPressureBand::Critical,
        };

        assert!(crate::runtime_quota_window_usable_for_auto_rotate(
            summary.five_hour.status
        ));
        assert_eq!(
            runtime_proxy_precommit_quota_block_reason(summary, RuntimeRouteKind::Responses, 2,),
            None
        );
        assert_eq!(
            runtime_proxy_precommit_quota_block_reason(summary, RuntimeRouteKind::Compact, 2),
            None
        );
    }
}

#[test]
fn precommit_block_reason_allows_weekly_critical_when_five_hour_is_ready() {
    let summary = RuntimeProxyQuotaSummary {
        five_hour: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Ready,
            remaining_percent: 85,
            reset_at: 200,
        },
        weekly: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Critical,
            remaining_percent: 1,
            reset_at: 300,
        },
        route_band: RuntimeSelectionQuotaPressureBand::Critical,
    };

    assert_eq!(
        runtime_proxy_precommit_quota_block_reason(summary, RuntimeRouteKind::Responses, 2,),
        None
    );
}

#[test]
fn precommit_block_reason_allows_weekly_exhausted_when_five_hour_is_ready() {
    let summary = RuntimeProxyQuotaSummary {
        five_hour: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Ready,
            remaining_percent: 80,
            reset_at: i64::MAX,
        },
        weekly: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Exhausted,
            remaining_percent: 0,
            reset_at: 300,
        },
        route_band: RuntimeSelectionQuotaPressureBand::Exhausted,
    };

    assert_eq!(
        runtime_proxy_precommit_quota_block_reason(summary, RuntimeRouteKind::Responses, 2,),
        None
    );
}

#[test]
fn precommit_quota_gate_blocks_five_hour_exhausted_continuation_snapshot_before_reprobe() {
    let summary = RuntimeProxyQuotaSummary {
        five_hour: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Exhausted,
            remaining_percent: 0,
            reset_at: 300,
        },
        weekly: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Ready,
            remaining_percent: 80,
            reset_at: i64::MAX,
        },
        route_band: RuntimeSelectionQuotaPressureBand::Exhausted,
    };

    assert_eq!(
        runtime_proxy_precommit_quota_gate_initial_decision(
            RuntimeProxyPrecommitQuotaGateInitialInput {
                summary,
                source: Some(RuntimeSelectionQuotaSource::PersistedSnapshot),
                route_kind: RuntimeRouteKind::Websocket,
                has_continuation_context: true,
                responses_critical_floor_percent: 2,
            },
        ),
        RuntimeProxyPrecommitQuotaGateInitialDecision::Block {
            reason: RuntimePrecommitQuotaBlockReason::ExhaustedBeforeSend,
        }
    );
}

#[test]
fn precommit_quota_gate_requests_refresh_for_unknown_main_lane_quota() {
    let summary = RuntimeProxyQuotaSummary {
        five_hour: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Unknown,
            remaining_percent: 0,
            reset_at: i64::MAX,
        },
        weekly: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Ready,
            remaining_percent: 80,
            reset_at: i64::MAX,
        },
        route_band: RuntimeSelectionQuotaPressureBand::Unknown,
    };

    assert_eq!(
        runtime_proxy_precommit_quota_gate_initial_decision(
            RuntimeProxyPrecommitQuotaGateInitialInput {
                summary,
                source: None,
                route_kind: RuntimeRouteKind::Responses,
                has_continuation_context: false,
                responses_critical_floor_percent: 2,
            },
        ),
        RuntimeProxyPrecommitQuotaGateInitialDecision::RefreshRequired
    );
}

#[test]
fn precommit_quota_gate_final_blocks_unknown_quota_only_when_pool_fallback_exists() {
    let summary = RuntimeProxyQuotaSummary {
        five_hour: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Unknown,
            remaining_percent: 0,
            reset_at: i64::MAX,
        },
        weekly: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Ready,
            remaining_percent: 80,
            reset_at: i64::MAX,
        },
        route_band: RuntimeSelectionQuotaPressureBand::Unknown,
    };

    assert_eq!(
        runtime_proxy_precommit_quota_gate_final_decision(
            RuntimeProxyPrecommitQuotaGateFinalInput {
                summary,
                source: None,
                route_kind: RuntimeRouteKind::Responses,
                has_alternative_quota_profile: true,
                responses_critical_floor_percent: 2,
            },
        ),
        RuntimeProxyPrecommitQuotaGateFinalDecision::Block {
            reason: RuntimePrecommitQuotaBlockReason::WindowsUnavailableAfterReprobe,
        }
    );
    assert_eq!(
        runtime_proxy_precommit_quota_gate_final_decision(
            RuntimeProxyPrecommitQuotaGateFinalInput {
                summary,
                source: None,
                route_kind: RuntimeRouteKind::Responses,
                has_alternative_quota_profile: false,
                responses_critical_floor_percent: 2,
            },
        ),
        RuntimeProxyPrecommitQuotaGateFinalDecision::Proceed
    );

    assert_eq!(
        runtime_proxy_precommit_quota_gate_final_decision(
            RuntimeProxyPrecommitQuotaGateFinalInput {
                summary,
                source: Some(RuntimeSelectionQuotaSource::LiveProbe),
                route_kind: RuntimeRouteKind::Responses,
                has_alternative_quota_profile: true,
                responses_critical_floor_percent: 2,
            },
        ),
        RuntimeProxyPrecommitQuotaGateFinalDecision::Proceed
    );
}

#[test]
fn quota_snapshot_and_gate_keep_fixed_decisions_without_feature_fallback() {
    let snapshot = RuntimeProxyUsageSnapshot {
        checked_at: 100,
        five_hour_status: RuntimeSelectionQuotaWindowStatus::Exhausted,
        five_hour_remaining_percent: 0,
        five_hour_reset_at: 200,
        weekly_status: RuntimeSelectionQuotaWindowStatus::Ready,
        weekly_remaining_percent: 80,
        weekly_reset_at: i64::MAX,
    };
    let summary = runtime_proxy_quota_summary_from_usage_snapshot_at(
        snapshot,
        RuntimeRouteKind::Responses,
        150,
    );
    assert_eq!(
        summary,
        RuntimeProxyQuotaSummary {
            five_hour: RuntimeProxyQuotaWindowSummary {
                status: RuntimeSelectionQuotaWindowStatus::Exhausted,
                remaining_percent: 0,
                reset_at: 200,
            },
            weekly: RuntimeProxyQuotaWindowSummary {
                status: RuntimeSelectionQuotaWindowStatus::Ready,
                remaining_percent: 80,
                reset_at: i64::MAX,
            },
            route_band: RuntimeSelectionQuotaPressureBand::Exhausted,
        }
    );
    assert_eq!(
        runtime_proxy_quota_summary_blocking_reset_at(summary, RuntimeRouteKind::Responses, 2),
        Some(200)
    );
    let mut both_exhausted = summary;
    both_exhausted.weekly.status = RuntimeSelectionQuotaWindowStatus::Exhausted;
    both_exhausted.weekly.reset_at = 300;
    assert_eq!(
        runtime_proxy_quota_summary_blocking_reset_at(
            both_exhausted,
            RuntimeRouteKind::Responses,
            2
        ),
        Some(300)
    );
    assert!(runtime_proxy_usage_snapshot_is_usable(snapshot, 150, 0));
    assert!(!runtime_proxy_usage_snapshot_is_usable(snapshot, 250, 60));
    assert_eq!(
        runtime_proxy_quota_window_summary_from_usage_snapshot_at(
            RuntimeSelectionQuotaWindowStatus::Exhausted,
            0,
            200,
            250,
        ),
        RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Ready,
            remaining_percent: 100,
            reset_at: 200,
        }
    );

    let unknown = RuntimeProxyQuotaSummary {
        five_hour: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Unknown,
            remaining_percent: 0,
            reset_at: i64::MAX,
        },
        weekly: RuntimeProxyQuotaWindowSummary {
            status: RuntimeSelectionQuotaWindowStatus::Ready,
            remaining_percent: 80,
            reset_at: i64::MAX,
        },
        route_band: RuntimeSelectionQuotaPressureBand::Unknown,
    };
    assert_eq!(
        runtime_proxy_quota_summary_blocking_reset_at(unknown, RuntimeRouteKind::Responses, 2),
        None
    );
    assert!(runtime_proxy_quota_summary_requires_precommit_live_probe(
        unknown,
        None,
        RuntimeRouteKind::Responses,
    ));
    assert!(
        runtime_proxy_quota_summary_requires_live_source_after_probe(
            unknown,
            None,
            RuntimeRouteKind::Responses,
        )
    );
    assert!(!runtime_proxy_quota_summary_requires_precommit_live_probe(
        unknown,
        Some(RuntimeSelectionQuotaSource::LiveProbe),
        RuntimeRouteKind::Responses,
    ));
    assert!(
        !runtime_proxy_quota_summary_requires_live_source_after_probe(
            unknown,
            None,
            RuntimeRouteKind::Compact,
        )
    );
}

#[test]
fn kernel_observability_labels_preserve_quota_contracts() {
    assert_eq!(
        RuntimePrecommitQuotaBlockReason::ExhaustedBeforeSend.as_str(),
        "quota_exhausted_before_send"
    );
    assert_eq!(
        RuntimePrecommitQuotaBlockReason::CriticalFloorBeforeSend.as_str(),
        "quota_critical_floor_before_send"
    );
    assert_eq!(
        RuntimePrecommitQuotaBlockReason::WindowsUnavailableAfterReprobe.as_str(),
        "quota_windows_unavailable_after_reprobe"
    );

    let bands = [
        (RuntimeSelectionQuotaPressureBand::Healthy, "quota_healthy"),
        (RuntimeSelectionQuotaPressureBand::Thin, "quota_thin"),
        (
            RuntimeSelectionQuotaPressureBand::Critical,
            "quota_critical",
        ),
        (
            RuntimeSelectionQuotaPressureBand::Exhausted,
            "quota_exhausted",
        ),
        (RuntimeSelectionQuotaPressureBand::Unknown, "quota_unknown"),
    ];
    for (band, expected) in bands {
        assert_eq!(runtime_proxy_quota_pressure_band_reason(band), expected);
    }

    let statuses = [
        (RuntimeSelectionQuotaWindowStatus::Ready, "ready"),
        (RuntimeSelectionQuotaWindowStatus::Thin, "thin"),
        (RuntimeSelectionQuotaWindowStatus::Critical, "critical"),
        (RuntimeSelectionQuotaWindowStatus::Exhausted, "exhausted"),
        (RuntimeSelectionQuotaWindowStatus::Unknown, "unknown"),
    ];
    for (status, expected) in statuses {
        assert_eq!(runtime_proxy_quota_window_status_reason(status), expected);
    }

    assert_eq!(
        runtime_selection_quota_source_label(RuntimeSelectionQuotaSource::LiveProbe),
        "probe_cache"
    );
    assert_eq!(
        runtime_selection_quota_source_label(RuntimeSelectionQuotaSource::PersistedSnapshot),
        "persisted_snapshot"
    );
}
