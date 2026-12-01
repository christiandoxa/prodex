use super::*;

#[test]
fn runtime_log_envelopes_preserve_caller_header_and_unicode_whitespace_rules() {
    for (line, timestamp, message) in [
        (
            "[β] \u{2003}event profile=alpha] later\u{2003}",
            Some("β"),
            "event profile=alpha] later",
        ),
        ("prefix] event profile=alpha", None, "event profile=alpha"),
        ("[] ", None, ""),
        ("[] event", Some(""), "event"),
        ("[unterminated", None, "[unterminated"),
        ("[x]event", None, "[x]event"),
        ("\u{2003}event\u{2003}", None, "event"),
    ] {
        assert_eq!(
            info_runtime_line_timestamp(line).as_deref(),
            timestamp,
            "{line:?}"
        );
        assert_eq!(info_runtime_log_message(line), message, "{line:?}");
    }
    assert_eq!(
        info_runtime_line_timestamp(r#"{"timestamp":"json] time","message":"[raw] event"}"#)
            .as_deref(),
        Some("json] time")
    );
    assert_eq!(
        info_runtime_line_timestamp(r#"{"timestamp":42,"message":"[raw] event"}"#),
        None
    );
}

#[test]
fn runtime_load_preserves_per_log_counts_and_stable_combined_order() {
    let now = runtime_log_timestamp_epoch("[2026-06-01 00:10:00 +00:00] fixture").unwrap();
    let text = concat!(
        "profile_inflight profile=alpha count=5\n",
        "profile_inflight profile=βeta count=1\n",
        "profile_inflight profile=alpha count=2\n",
        "[2026-06-01 00:09:00 +00:00] selection_pick profile=βeta five_hour_remaining=5 weekly_remaining=50\n",
        "[2026-06-01 00:08:00 +00:00] selection_pick profile=alpha five_hour_remaining=2 weekly_remaining=20\n",
        "[2026-06-01 00:09:00 +00:00] selection_keep_current profile=alpha five_hour_remaining=3 weekly_remaining=30\n",
        "[2026-06-01 00:09:00 +00:00] selection_pick profile=alpha five_hour_remaining=4 weekly_remaining=40\n",
        "[2026-06-01 00:00:00 +00:00] selection_pick profile=old five_hour_remaining=0 weekly_remaining=0\n",
    );
    let single = collect_info_runtime_load_summary_from_texts(1, [text], now, 60, 120);
    assert_eq!(
        (
            single.log_count,
            single.active_inflight_units,
            single.recent_selection_events,
            single.recent_first_timestamp,
            single.recent_last_timestamp
        ),
        (1, 3, 3, Some(now - 60), Some(now - 60))
    );
    assert_eq!(
        single
            .observations
            .iter()
            .map(|row| row.five_hour_remaining)
            .collect::<Vec<_>>(),
        [2, 3, 4, 5]
    );
    let combined = collect_info_runtime_load_summary_from_texts(
        99,
        [text, "profile_inflight profile=alpha count=7"],
        now,
        60,
        120,
    );
    assert_eq!(
        (
            combined.log_count,
            combined.active_inflight_units,
            combined.recent_selection_events,
            combined.recent_first_timestamp,
            combined.recent_last_timestamp
        ),
        (99, 10, 3, Some(now - 60), Some(now - 60))
    );
    assert_eq!(
        combined
            .observations
            .iter()
            .map(|row| (
                row.timestamp,
                row.profile.as_str(),
                row.five_hour_remaining,
                row.weekly_remaining
            ))
            .collect::<Vec<_>>(),
        [
            (now - 120, "alpha", 2, 20),
            (now - 60, "alpha", 3, 30),
            (now - 60, "alpha", 4, 40),
            (now - 60, "βeta", 5, 50),
        ]
    );
}

#[test]
fn runtime_load_recent_statistics_remain_independent_of_lookback_selection() {
    let now = runtime_log_timestamp_epoch("[2026-06-01 00:10:00 +00:00] fixture").unwrap();
    let text = concat!(
        "[2026-06-01 00:08:00 +00:00] selection_pick profile=alpha five_hour_remaining=2 weekly_remaining=20\n",
        "[2026-06-01 00:09:00 +00:00] selection_pick profile=alpha five_hour_remaining=3 weekly_remaining=30\n",
    );
    let summary = collect_info_runtime_load_summary_from_texts(1, [text], now, 120, 60);
    assert_eq!(summary.observations.len(), 1);
    assert_eq!(
        (
            summary.recent_selection_events,
            summary.recent_first_timestamp,
            summary.recent_last_timestamp
        ),
        (2, Some(now - 120), Some(now - 60))
    );
}

#[test]
fn runtime_load_empty_logs_keep_absent_recent_timestamps() {
    let summary = collect_info_runtime_load_summary_from_texts(3, ["", "invalid record"], 0, 0, 0);
    assert_eq!(
        (
            summary.log_count,
            summary.active_inflight_units,
            summary.recent_selection_events,
            summary.recent_first_timestamp,
            summary.recent_last_timestamp
        ),
        (3, 0, 0, None, None)
    );
    assert!(summary.observations.is_empty());
}

#[test]
fn runtime_load_keeps_saturating_cutoffs_and_wrapping_inflight_totals() {
    let text = format!(
        "profile_inflight profile=alpha count={}\n[2026-06-01 00:08:00 +00:00] selection_pick profile=alpha five_hour_remaining=2 weekly_remaining=20",
        usize::MAX
    );
    let logs = [text.as_str(), "profile_inflight profile=alpha count=3"];
    let lower = collect_info_runtime_load_summary_from_texts(2, logs, i64::MIN, 1, 1);
    let upper = collect_info_runtime_load_summary_from_texts(2, logs, i64::MAX, -1, -1);
    assert_eq!(
        (lower.active_inflight_units, upper.active_inflight_units),
        (2, 2)
    );
    assert_eq!(lower.recent_selection_events, 1);
    assert_eq!(lower.observations.len(), 1);
    assert_eq!(upper.recent_selection_events, 0);
    assert!(upper.observations.is_empty());
}

#[test]
fn runtime_load_sorts_large_reverse_ordered_log() {
    use chrono::TimeZone as _;
    use std::fmt::Write as _;

    let mut text = String::new();
    for timestamp in (0..4096).rev() {
        let timestamp = chrono::Utc.timestamp_opt(timestamp, 0).single().unwrap();
        writeln!(
            text,
            "[{}] selection_pick profile=alpha five_hour_remaining=2 weekly_remaining=20",
            timestamp.format("%Y-%m-%d %H:%M:%S +00:00")
        )
        .unwrap();
    }
    let summary = collect_info_runtime_load_summary_from_texts(1, [text], 4095, 4095, 4095);
    assert_eq!(summary.recent_selection_events, 4096);
    assert_eq!(summary.recent_first_timestamp, Some(0));
    assert_eq!(summary.recent_last_timestamp, Some(4095));
    assert!(
        summary
            .observations
            .iter()
            .map(|row| row.timestamp)
            .eq(0..4096)
    );
}

#[test]
fn runway_uses_the_latest_declining_quota_segment_after_a_reset() {
    let now = 10_000;
    let observations = [
        ("main", now - 3_600, 20),
        ("main", now - 1_800, 100),
        ("main", now, 80),
        ("second", now - 1_800, 90),
        ("second", now, 60),
    ]
    .map(
        |(profile, timestamp, remaining)| InfoRuntimeQuotaObservation {
            timestamp,
            profile: profile.to_string(),
            five_hour_remaining: remaining,
            weekly_remaining: 100,
        },
    );

    let estimate = estimate_info_runway(&observations, InfoQuotaWindow::FiveHour, 140, now, 900)
        .unwrap()
        .expect("estimate should use the post-reset observations");

    assert_eq!(estimate.observed_profiles, 2);
    assert_eq!(estimate.observed_span_seconds, 1_800);
    assert_eq!(estimate.burn_per_hour, 100.0);
    assert_eq!(estimate.exhaust_at, now + 5_040);
}

#[test]
fn weekly_runway_retains_observation_order_at_equal_timestamps() {
    let observations =
        [(300, 90), (100, 10), (250, 100), (300, 70), (200, 100)].map(|(timestamp, remaining)| {
            InfoRuntimeQuotaObservation {
                timestamp,
                profile: "alpha".to_owned(),
                five_hour_remaining: 100,
                weekly_remaining: remaining,
            }
        });
    let estimate = estimate_info_runway(&observations, InfoQuotaWindow::Weekly, 30, 900, 10)
        .unwrap()
        .expect("latest quota segment should yield an estimate");
    assert_eq!(estimate.burn_per_hour, 1_080.0);
    assert_eq!(estimate.observed_profiles, 1);
    assert_eq!(estimate.observed_span_seconds, 100);
    assert_eq!(estimate.exhaust_at, 1_000);
}

#[test]
fn runway_rejects_nonfinite_burn_and_oversized_profile_names() {
    let observations = [100, 50].map(|remaining| InfoRuntimeQuotaObservation {
        timestamp: 0,
        profile: "alpha".to_owned(),
        five_hour_remaining: remaining,
        weekly_remaining: 0,
    });
    let error =
        estimate_info_runway(&observations, InfoQuotaWindow::FiveHour, 50, 100, 0).unwrap_err();
    assert_eq!(error.to_string(), "invalid quota runway burn rate");

    let invalid = InfoRuntimeQuotaObservation {
        profile: "x".repeat(65_537),
        ..observations[0].clone()
    };
    let error = estimate_info_runway(&[invalid], InfoQuotaWindow::FiveHour, 0, 100, 1).unwrap_err();
    assert_eq!(
        error.to_string(),
        "quota runway profile name exceeds 65536 bytes"
    );
}

#[test]
fn runway_reports_exhaustion_without_observations() {
    let estimate = estimate_info_runway(&[], InfoQuotaWindow::Weekly, 0, 77, 60)
        .unwrap()
        .expect("exhausted quota is a valid estimate");
    assert_eq!(estimate.exhaust_at, 77);
    assert_eq!(estimate.observed_profiles, 0);
}
