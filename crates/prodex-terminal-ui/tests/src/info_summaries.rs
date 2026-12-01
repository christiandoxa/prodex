use super::*;

#[test]
fn human_values_preserve_status_format_and_rounding() {
    assert_eq!(format_human_bytes(999), "999 B");
    assert_eq!(format_human_bytes(1024), "1.0 KiB");
    assert_eq!(format_human_bytes(1536), "1.5 KiB");
    assert_eq!(format_human_bytes(u64::MAX), "16777216.0 TiB");
    assert_eq!(format_human_count(999), "999");
    assert_eq!(format_human_count(1_250), "1.3K");
    assert_eq!(format_human_count(999_999), "1000.0K");
    assert_eq!(format_human_count(1_500), "1.5K");
    assert_eq!(format_memory_percent(512, 1024), "50.0%");
    assert_eq!(format_memory_percent(512, 0), "0.0%");
    assert_eq!(
        format_token_efficiency(200, 50, 100),
        "cache hit 25.0% · output share 33.3%"
    );
    assert_eq!(
        format_token_efficiency(u64::MAX, 0, u64::MAX),
        "cache hit 0.0% · output share 100.0%"
    );
}

#[test]
fn info_load_summary_uses_observed_span_or_fallback_window() {
    let mut summary = InfoLoadSummaryDisplay {
        log_count: 2,
        active_inflight_units: 3,
        recent_selection_events: 4,
        recent_first_timestamp: Some(100),
        recent_last_timestamp: Some(3_760),
    };
    assert_eq!(
        format_info_load_summary_display(summary, 1, 1_800),
        "4 selection event(s) over 1h 1m; inflight units 3; 2 active runtime log(s)"
    );
    summary.recent_last_timestamp = None;
    assert_eq!(
        format_info_load_summary_display(summary, 1, -61),
        "4 selection event(s) over -2m; inflight units 3; 2 active runtime log(s)"
    );
}

#[test]
fn info_quota_policy_and_log_summaries_keep_display_text() {
    assert_eq!(
        format_info_quota_data_summary_display(3, 1, 1, 1),
        "3 quota-compatible profile(s): live=1, snapshot=1, unavailable=1"
    );
    assert_eq!(
        format_info_quota_data_summary_display(0, 0, 0, 0),
        "No quota-compatible profiles"
    );
    let policy_path = "/home/test-user/policy.toml";
    assert_eq!(
        format_runtime_policy_summary_display(Some(policy_path), Some(7)),
        format!("{policy_path} (v7)")
    );
    for (path, version) in [
        (Some(policy_path), None),
        (Some(""), Some(7)),
        (None, Some(7)),
    ] {
        assert_eq!(
            format_runtime_policy_summary_display(path, version),
            "disabled"
        );
    }
    assert_eq!(
        format_runtime_logs_summary_display("/home/test-user/logs", "json"),
        "/home/test-user/logs (json)"
    );
    assert_eq!(
        format_info_pool_remaining_display(42, 2, Some("in 1h")),
        "42% across 2 profile(s); earliest reset in 1h"
    );
    assert_eq!(
        format_info_pool_remaining_display(42, 0, Some("in 1h")),
        "Unavailable"
    );
}

#[test]
fn info_runtime_tuning_summaries_keep_field_order_and_units() {
    assert_eq!(
        format_runtime_tuning_workers_display(RuntimeTuningWorkersDisplay {
            worker_count: 1,
            long_lived_worker_count: 2,
            async_worker_count: 3,
            probe_refresh_worker_count: 4,
            active_request_limit: 5,
            long_lived_queue_capacity: 6,
            lane_responses: 7,
            lane_compact: 8,
            lane_websocket: 9,
            lane_standard: 10,
            websocket_connect_worker_count: 11,
            websocket_connect_queue_capacity: 12,
            websocket_connect_overflow_capacity: 13,
            websocket_dns_worker_count: 14,
            websocket_dns_queue_capacity: 15,
            websocket_dns_overflow_capacity: 16,
        }),
        "workers proxy=1, long-lived=2, async=3, probe-refresh=4; active=5, queue=6; lanes responses=7, compact=8, websocket=9, standard=10; ws-connect workers=11, queue=12, overflow=13; ws-dns workers=14, queue=15, overflow=16"
    );
    assert_eq!(
        format_runtime_tuning_budgets_display(RuntimeTuningBudgetsDisplay {
            precommit_attempt_limit: 1,
            precommit_budget_ms: 2,
            pressure_precommit_attempt_limit: 3,
            pressure_precommit_budget_ms: 4,
            continuation_precommit_attempt_limit: 5,
            continuation_precommit_budget_ms: 6,
            admission_wait_budget_ms: 7,
            pressure_admission_wait_budget_ms: 8,
            long_lived_queue_wait_budget_ms: 9,
            pressure_long_lived_queue_wait_budget_ms: 10,
        }),
        "precommit=1x/2ms, pressure-precommit=3x/4ms, continuation=5x/6ms; admission=7ms, pressure-admission=8ms, long-lived=9ms, pressure-long-lived=10ms"
    );
    assert_eq!(
        format_runtime_tuning_transport_display(RuntimeTuningTransportDisplay {
            http_connect_timeout_ms: 1,
            stream_idle_timeout_ms: 2,
            sse_lookahead_timeout_ms: 3,
            websocket_connect_timeout_ms: 4,
            websocket_precommit_progress_timeout_ms: 5,
            websocket_happy_eyeballs_delay_ms: 6,
            websocket_previous_response_reuse_stale_ms: 7,
            profile_inflight_soft_limit: 8,
            profile_inflight_hard_limit: 9,
        }),
        "http-connect=1ms, stream-idle=2ms, sse-lookahead=3ms; ws-connect=4ms, ws-progress=5ms, ws-happy=6ms, ws-stale-reuse=7ms; inflight soft/hard=8/9"
    );
}
