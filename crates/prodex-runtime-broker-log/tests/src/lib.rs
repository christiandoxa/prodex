use super::*;
use std::io::Write;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

static CONTINUITY_CACHE_TEST_LOCK: Mutex<()> = Mutex::new(());

fn lock_continuity_cache() -> MutexGuard<'static, ()> {
    CONTINUITY_CACHE_TEST_LOCK
        .lock()
        .expect("continuity cache test lock should be available")
}

fn temp_log_path(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time should be after unix epoch")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "prodex-runtime-broker-log-{name}-{}-{nanos}.log",
        std::process::id()
    ))
}

#[test]
fn live_continuity_metrics_count_pending_and_flushed_events_once() {
    let _guard = lock_continuity_cache();
    let log_path = temp_log_path("live-continuity");
    let line =
        "[2026-04-22 10:00:00.000 +00:00] stale_continuation reason=previous_response_not_found\n";
    fs::write(&log_path, line).unwrap();
    runtime_proxy_record_continuity_failure_reason_for_log_path(
        &log_path,
        "stale_continuation",
        "previous_response_not_found",
    );
    let collect = || {
        let parsed = runtime_broker_cached_continuity_failure_reason_metrics(&log_path);
        let snapshot = runtime_proxy_continuity_failure_reason_metrics_snapshot(&log_path).unwrap();
        prodex_runtime_broker::runtime_broker_continuity_failure_reason_metrics_with_live(
            parsed,
            &snapshot.baseline_metrics,
            snapshot.live_metrics,
        )
    };

    let pending = collect();
    assert_eq!(
        pending.stale_continuation,
        BTreeMap::from([("previous_response_not_found".to_string(), 2)])
    );
    fs::OpenOptions::new()
        .append(true)
        .open(&log_path)
        .unwrap()
        .write_all(line.as_bytes())
        .unwrap();
    assert_eq!(collect(), pending);

    fs::remove_file(&log_path).unwrap();
    assert!(runtime_proxy_continuity_failure_reason_metrics_snapshot(&log_path).is_none());
}

#[test]
fn live_continuity_metrics_evict_the_least_recently_used_log() {
    let _guard = lock_continuity_cache();
    clear_all_runtime_proxy_continuity_failure_reason_metrics_for_test();
    let limit = DEFAULT_RUNTIME_PROXY_CONTINUITY_FAILURE_REASON_METRICS_STORE_LIMIT;
    let paths = (0..=limit)
        .map(|index| temp_log_path(&format!("live-evict-{index}")))
        .collect::<Vec<_>>();
    for log_path in &paths {
        runtime_proxy_record_continuity_failure_reason_for_log_path(
            log_path,
            "stale_continuation",
            "previous_response_not_found",
        );
    }

    assert_eq!(
        runtime_proxy_continuity_failure_reason_metrics_store_entry_count_for_test(),
        limit
    );
    assert!(runtime_proxy_continuity_failure_reason_metrics_snapshot(&paths[0]).is_none());
    assert!(runtime_proxy_continuity_failure_reason_metrics_snapshot(&paths[limit]).is_some());
    clear_all_runtime_proxy_continuity_failure_reason_metrics_for_test();
}

#[test]
fn continuity_failure_reason_metrics_follow_runtime_log_summary() {
    let _guard = lock_continuity_cache();
    clear_runtime_broker_continuity_failure_reason_cache_for_test();
    let log_path = temp_log_path("reasons");
    fs::write(
            &log_path,
            concat!(
                "[2026-04-22 10:00:00.000 +00:00] request=3 transport=websocket route=websocket websocket_session=sess-1 chain_retried_owner profile=second previous_response_id=resp-second delay_ms=20 reason=previous_response_not_found_locked_affinity via=-\n",
                "[2026-04-22 10:00:00.001 +00:00] request=3 websocket_session=sess-1 stale_continuation reason=websocket_reuse_watchdog_locked_affinity profile=second event=timeout\n",
                "[2026-04-22 10:00:00.002 +00:00] request=4 transport=http route=responses stale_continuation reason=previous_response_not_found profile=main\n",
                "[2026-04-22 10:00:00.003 +00:00] request=3 transport=websocket route=websocket websocket_session=sess-1 chain_dead_upstream_confirmed profile=second previous_response_id=resp-second reason=previous_response_not_found_locked_affinity via=- event=-\n"
            ),
        )
        .expect("test log should write");

    let metrics = runtime_broker_cached_continuity_failure_reason_metrics(&log_path);

    assert_eq!(
        metrics.chain_retried_owner,
        BTreeMap::from([("previous_response_not_found_locked_affinity".to_string(), 1)])
    );
    assert_eq!(
        metrics.chain_dead_upstream_confirmed,
        BTreeMap::from([("previous_response_not_found_locked_affinity".to_string(), 1)])
    );
    assert_eq!(
        metrics.stale_continuation,
        BTreeMap::from([
            ("previous_response_not_found".to_string(), 1),
            ("websocket_reuse_watchdog_locked_affinity".to_string(), 1),
        ])
    );

    fs::remove_file(&log_path).expect("test log should clean up");
}

#[test]
fn continuity_failure_reason_metrics_reuse_cached_summary_for_unchanged_log() {
    let _guard = lock_continuity_cache();
    clear_runtime_broker_continuity_failure_reason_cache_for_test();
    let log_path = temp_log_path("cache-hit");
    fs::write(
            &log_path,
            "[2026-04-22 10:00:00.000 +00:00] request=8 transport=http route=responses stale_continuation reason=previous_response_not_found profile=main\n",
        )
        .expect("test log should write");

    let first = runtime_broker_cached_continuity_failure_reason_metrics(&log_path);
    assert_eq!(
        runtime_broker_continuity_failure_reason_cache_stats_for_test(),
        RuntimeBrokerContinuityFailureReasonCacheStats {
            full_rebuilds: 1,
            incremental_updates: 0,
            hits: 0,
            misses: 1,
            entries: 1,
        }
    );

    let second = runtime_broker_cached_continuity_failure_reason_metrics(&log_path);
    assert_eq!(second, first);
    assert_eq!(
        runtime_broker_continuity_failure_reason_cache_stats_for_test(),
        RuntimeBrokerContinuityFailureReasonCacheStats {
            full_rebuilds: 1,
            incremental_updates: 0,
            hits: 1,
            misses: 1,
            entries: 1,
        }
    );

    fs::remove_file(&log_path).expect("test log should clean up");
}

#[test]
fn continuity_failure_reason_metrics_incrementally_update_when_log_appends() {
    let _guard = lock_continuity_cache();
    clear_runtime_broker_continuity_failure_reason_cache_for_test();
    let log_path = temp_log_path("cache-invalidate");
    fs::write(
            &log_path,
            "[2026-04-22 10:00:00.000 +00:00] request=5 transport=http route=responses stale_continuation reason=previous_response_not_found profile=main\n",
        )
        .expect("test log should write");

    let first = runtime_broker_cached_continuity_failure_reason_metrics(&log_path);
    assert_eq!(
        first.stale_continuation,
        BTreeMap::from([("previous_response_not_found".to_string(), 1)])
    );
    assert_eq!(
        runtime_broker_continuity_failure_reason_cache_stats_for_test(),
        RuntimeBrokerContinuityFailureReasonCacheStats {
            full_rebuilds: 1,
            incremental_updates: 0,
            hits: 0,
            misses: 1,
            entries: 1,
        }
    );

    let mut log = fs::OpenOptions::new()
        .append(true)
        .open(&log_path)
        .expect("test log should open");
    writeln!(
            log,
            "[2026-04-22 10:00:00.001 +00:00] request=5 transport=websocket route=websocket websocket_session=sess-5 chain_retried_owner profile=main previous_response_id=resp-5 delay_ms=20 reason=previous_response_not_found_locked_affinity via=-"
        )
        .expect("test log should append");
    drop(log);

    let second = runtime_broker_cached_continuity_failure_reason_metrics(&log_path);
    assert_eq!(
        second.chain_retried_owner,
        BTreeMap::from([("previous_response_not_found_locked_affinity".to_string(), 1)])
    );
    assert_eq!(
        second.stale_continuation,
        BTreeMap::from([("previous_response_not_found".to_string(), 1)])
    );
    assert_eq!(
        runtime_broker_continuity_failure_reason_cache_stats_for_test(),
        RuntimeBrokerContinuityFailureReasonCacheStats {
            full_rebuilds: 1,
            incremental_updates: 1,
            hits: 0,
            misses: 2,
            entries: 1,
        }
    );

    fs::remove_file(&log_path).expect("test log should clean up");
}

#[test]
fn continuity_failure_reason_metrics_wait_for_complete_appended_line() {
    let _guard = lock_continuity_cache();
    clear_runtime_broker_continuity_failure_reason_cache_for_test();
    let log_path = temp_log_path("partial-line");
    fs::write(
        &log_path,
        "stale_continuation reason=previous_response_not_found",
    )
    .expect("partial test log should write");

    let partial = runtime_broker_cached_continuity_failure_reason_metrics(&log_path);
    assert!(partial.stale_continuation.is_empty());

    let mut log = fs::OpenOptions::new()
        .append(true)
        .open(&log_path)
        .expect("partial test log should open");
    writeln!(log).expect("partial test log should complete");
    drop(log);

    let complete = runtime_broker_cached_continuity_failure_reason_metrics(&log_path);
    assert_eq!(
        complete.stale_continuation,
        BTreeMap::from([("previous_response_not_found".to_string(), 1)])
    );

    fs::remove_file(&log_path).expect("test log should clean up");
}

#[test]
fn continuity_failure_reason_metrics_enforce_exact_line_limit_and_continue() {
    const LIMIT: usize = 1024 * 1024;
    let _guard = lock_continuity_cache();
    clear_runtime_broker_continuity_failure_reason_cache_for_test();
    let log_path = temp_log_path("oversized-line");
    let mut content = b"stale_continuation reason=exact-limit ".to_vec();
    content.resize(LIMIT - 1, b' ');
    content.push(b'\n');
    content.extend_from_slice(b"stale_continuation reason=over-limit ");
    content.resize(2 * LIMIT, b' ');
    content.extend_from_slice(b"\nstale_continuation reason=previous_response_not_found\n");
    fs::write(&log_path, content).expect("boundary test log should write");

    let metrics = runtime_broker_cached_continuity_failure_reason_metrics(&log_path);

    assert_eq!(
        metrics.stale_continuation,
        BTreeMap::from([
            ("exact-limit".to_owned(), 1),
            ("previous_response_not_found".to_owned(), 1),
        ])
    );
    fs::remove_file(&log_path).expect("test log should clean up");
}

#[test]
fn broker_log_framing_retains_incomplete_tail_until_newline() {
    let _guard = lock_continuity_cache();
    clear_runtime_broker_continuity_failure_reason_cache_for_test();
    let log_path = temp_log_path("partial-frame");
    let first = b"chain_retried_owner reason=first\n";
    let partial = b"stale_continuation reason=second";
    let mut contents = [first.as_slice(), partial.as_slice()].concat();
    fs::write(&log_path, &contents).unwrap();

    let (metrics, parsed_len) = runtime_broker_continuity_failure_reason_metrics_from_log_range(
        &log_path,
        0,
        contents.len() as u64,
    )
    .unwrap();
    assert_eq!(parsed_len, first.len() as u64);
    assert_eq!(metrics.chain_retried_owner.get("first"), Some(&1));
    assert!(metrics.stale_continuation.is_empty());

    contents.push(b'\n');
    fs::write(&log_path, &contents).unwrap();
    let (delta, parsed_end) = runtime_broker_continuity_failure_reason_metrics_from_log_range(
        &log_path,
        parsed_len,
        contents.len() as u64,
    )
    .unwrap();
    assert_eq!(parsed_end, contents.len() as u64);
    assert_eq!(delta.stale_continuation.get("second"), Some(&1));
    fs::remove_file(log_path).unwrap();
}

#[test]
fn broker_log_framing_discards_oversize_and_recovers_on_following_lines() {
    let _guard = lock_continuity_cache();
    clear_runtime_broker_continuity_failure_reason_cache_for_test();
    let log_path = temp_log_path("skip-overflow");
    let mut contents = Vec::new();
    contents.extend_from_slice(b"chain_retried_owner reason=before\r\n");
    contents.extend(std::iter::repeat_n(b'x', 1024 * 1024));
    contents.extend_from_slice(b"stale_continuation reason=poisoned\n");
    contents.extend_from_slice(b"chain_dead_upstream_confirmed reason=after\n");
    contents.extend_from_slice(b"stale_continuation reason=last-partial");

    fs::write(&log_path, &contents).unwrap();
    let (metrics, parsed_len) = runtime_broker_continuity_failure_reason_metrics_from_log_range(
        &log_path,
        0,
        contents.len() as u64,
    )
    .unwrap();
    assert_eq!(metrics.chain_retried_owner.get("before"), Some(&1));
    assert_eq!(metrics.chain_dead_upstream_confirmed.get("after"), Some(&1));
    assert!(metrics.stale_continuation.is_empty());
    assert!(parsed_len < contents.len() as u64);
    assert_eq!(
        parsed_len,
        contents.len() as u64 - b"stale_continuation reason=last-partial".len() as u64,
    );

    contents.push(b'\n');
    fs::write(&log_path, &contents).unwrap();
    let (last, end) = runtime_broker_continuity_failure_reason_metrics_from_log_range(
        &log_path,
        parsed_len,
        contents.len() as u64,
    )
    .unwrap();
    assert_eq!(last.stale_continuation.get("last-partial"), Some(&1));
    assert_eq!(end, contents.len() as u64);
    fs::remove_file(log_path).unwrap();
}
