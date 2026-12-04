use serde_json::{Map, Value};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const DEFAULT_RUNTIME_LIVE_LOG_MAX_ENTRIES: usize = 512;
pub const DEFAULT_RUNTIME_LIVE_LOG_MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_LIVE_LOG_TOTAL_ENTRIES: usize = 2048;
const MAX_LIVE_LOG_TOTAL_BYTES: usize = 8 * 1024 * 1024;
const MAX_LIVE_LOG_PATHS: usize = 64;
const MAX_LIVE_LOG_RECORD_BYTES: usize = 128 * 1024;
const MAX_LIVE_LOG_STRING_BYTES: usize = 8 * 1024;
const PLAIN_TEXT_PREFIX_RESERVE_BYTES: usize = 32;
const TRUNCATION_MARKER: &str = " …[truncated]";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeLiveLogEntry {
    pub sequence: u64,
    pub line: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeLiveLogSnapshot {
    pub cursor: u64,
    pub dropped: u64,
    pub entries: Vec<RuntimeLiveLogEntry>,
}

#[derive(Debug, Default)]
struct RuntimeLiveLogPath {
    entries: VecDeque<RuntimeLiveLogEntry>,
    bytes: usize,
    dropped: u64,
    last_sequence: u64,
}

#[derive(Debug, Default)]
struct RuntimeLiveLogState {
    next_sequence: u64,
    total_entries: usize,
    total_bytes: usize,
    paths: BTreeMap<PathBuf, RuntimeLiveLogPath>,
}

#[derive(Debug, Default)]
pub(super) struct RuntimeLiveLogStore {
    state: Mutex<RuntimeLiveLogState>,
}

impl RuntimeLiveLogStore {
    pub(super) fn append(&self, path: &Path, line: &str) -> serde_json::Result<()> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let line = bounded_live_log_line(line)?;
        let sequence = state.next_sequence.saturating_add(1);
        state.next_sequence = sequence;
        let path = path.to_path_buf();
        let entry = RuntimeLiveLogEntry { sequence, line };
        let entry_bytes = entry.line.len();
        let (removed_count, removed_bytes) = {
            let bucket = state.paths.entry(path).or_default();
            bucket.last_sequence = sequence;
            bucket.bytes = bucket.bytes.saturating_add(entry_bytes);
            bucket.entries.push_back(entry);
            let mut removed_count = 0_usize;
            let mut removed_bytes = 0_usize;
            while bucket.entries.len() > DEFAULT_RUNTIME_LIVE_LOG_MAX_ENTRIES
                || bucket.bytes > DEFAULT_RUNTIME_LIVE_LOG_MAX_BYTES
            {
                let removed = bucket
                    .entries
                    .pop_front()
                    .expect("overfull live-log path has entries");
                let removed_len = removed.line.len();
                bucket.bytes = bucket.bytes.saturating_sub(removed_len);
                bucket.dropped = bucket.dropped.saturating_add(1);
                removed_count += 1;
                removed_bytes = removed_bytes.saturating_add(removed_len);
            }
            (removed_count, removed_bytes)
        };
        state.total_entries = state
            .total_entries
            .saturating_add(1)
            .saturating_sub(removed_count);
        state.total_bytes = state
            .total_bytes
            .saturating_add(entry_bytes)
            .saturating_sub(removed_bytes);

        while state.total_entries > MAX_LIVE_LOG_TOTAL_ENTRIES
            || state.total_bytes > MAX_LIVE_LOG_TOTAL_BYTES
            || state.paths.len() > MAX_LIVE_LOG_PATHS
        {
            let (oldest_path, _) = state
                .paths
                .iter()
                .min_by_key(|(_, bucket)| bucket.last_sequence)
                .expect("overfull live-log store has paths");
            let oldest_path = oldest_path.clone();
            if let Some(removed) = state.paths.remove(&oldest_path) {
                state.total_entries = state.total_entries.saturating_sub(removed.entries.len());
                state.total_bytes = state.total_bytes.saturating_sub(removed.bytes);
            }
        }
        Ok(())
    }

    pub(super) fn snapshot_after(
        &self,
        path: &Path,
        after: u64,
        limit: usize,
    ) -> RuntimeLiveLogSnapshot {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let bucket = state.paths.get(path);
        let entries = bucket
            .into_iter()
            .flat_map(|bucket| &bucket.entries)
            .skip_while(|entry| entry.sequence <= after)
            .take(limit.min(DEFAULT_RUNTIME_LIVE_LOG_MAX_ENTRIES))
            .cloned()
            .collect::<Vec<_>>();
        RuntimeLiveLogSnapshot {
            cursor: entries
                .last()
                .map_or(state.next_sequence, |entry| entry.sequence),
            dropped: bucket.map_or(0, |bucket| bucket.dropped),
            entries,
        }
    }
}

fn bounded_live_log_line(line: &str) -> serde_json::Result<String> {
    if line.len() <= MAX_LIVE_LOG_RECORD_BYTES {
        return Ok(line.to_owned());
    }
    if let Some(json_line) = bounded_live_log_json(line)? {
        return Ok(json_line);
    }
    let prefix_end =
        line.ceil_char_boundary(MAX_LIVE_LOG_RECORD_BYTES - PLAIN_TEXT_PREFIX_RESERVE_BYTES);
    Ok(format!("{}{TRUNCATION_MARKER}\n", &line[..prefix_end]))
}

fn live_log_clipped_value(value: &mut Value) -> serde_json::Result<String> {
    let mut pending = vec![&mut *value];
    while let Some(value) = pending.pop() {
        match value {
            Value::String(text) if text.len() > MAX_LIVE_LOG_STRING_BYTES => {
                text.truncate(text.ceil_char_boundary(MAX_LIVE_LOG_STRING_BYTES));
                text.push_str(TRUNCATION_MARKER);
            }
            Value::Array(children) => pending.extend(children.iter_mut()),
            Value::Object(children) => pending.extend(children.values_mut()),
            _ => {}
        }
    }
    serde_json::to_string(value)
}

fn bounded_live_log_json(line: &str) -> serde_json::Result<Option<String>> {
    let Ok(mut value) = serde_json::from_str::<Value>(line.trim_end()) else {
        return Ok(None);
    };
    let mut serialized = live_log_clipped_value(&mut value)?;
    if serialized.len() > MAX_LIVE_LOG_RECORD_BYTES {
        let mut fields = match value {
            Value::Object(fields) => fields,
            _ => Map::new(),
        };
        let mut compact = Map::new();
        if let Some(event) = fields.remove("event") {
            compact.insert("event".to_owned(), event);
        }
        compact.insert(
            "message".to_owned(),
            Value::String("[live log record truncated]".to_owned()),
        );
        for key in ["pid", "timestamp"] {
            if let Some(value) = fields.remove(key) {
                compact.insert(key.to_owned(), value);
            }
        }
        serialized = serde_json::to_string(&compact)?;
    }
    serialized.push('\n');
    Ok(Some(serialized))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, mpsc::sync_channel};
    use std::thread;
    use std::time::Duration;

    fn dropped_marker(marker: super::super::RuntimeDroppedLogMarker) -> String {
        format!("dropped={}\n", marker.dropped_count)
    }

    #[test]
    fn append_contention_retains_event_after_state_is_released() {
        let store = Arc::new(RuntimeLiveLogStore::default());
        let path = PathBuf::from("runtime.log");
        let state = store.state.lock().unwrap();
        let (done_tx, done_rx) = sync_channel(0);
        let append_store = Arc::clone(&store);
        let append_path = path.clone();
        let append_thread = thread::spawn(move || {
            append_store.append(&append_path, "event\n").unwrap();
            done_tx.send(()).unwrap();
        });

        assert!(done_rx.recv_timeout(Duration::from_millis(50)).is_err());
        drop(state);
        done_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        append_thread.join().unwrap();

        let snapshot = store.snapshot_after(&path, 0, 1);
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.dropped, 0);
        assert_eq!(snapshot.entries[0].line, "event\n");
    }

    #[test]
    fn snapshot_contention_waits_for_a_coherent_live_state() {
        let store = Arc::new(RuntimeLiveLogStore::default());
        let path = PathBuf::from("runtime.log");
        store.append(&path, "before\n").unwrap();
        let state = store.state.lock().unwrap();
        let (snapshot_tx, snapshot_rx) = sync_channel(0);
        let snapshot_store = Arc::clone(&store);
        let snapshot_path = path.clone();
        let snapshot_thread = thread::spawn(move || {
            snapshot_tx
                .send(snapshot_store.snapshot_after(&snapshot_path, 0, 1))
                .unwrap();
        });

        assert!(snapshot_rx.recv_timeout(Duration::from_millis(50)).is_err());
        drop(state);
        let snapshot = snapshot_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        snapshot_thread.join().unwrap();

        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.dropped, 0);
        assert_eq!(snapshot.entries[0].line, "before\n");
    }

    #[test]
    fn token_usage_event_survives_live_store_contention() {
        let path = PathBuf::from("token-usage.log");
        let logger =
            super::super::RuntimeAsyncLogger::new_with_recording(4, dropped_marker, false).unwrap();
        let live_state = logger.handle.inner.live.state.lock().unwrap();
        logger.try_enqueue(&path, "token_usage request=7 output_tokens=4\n".to_string());

        let (flushed_tx, flushed_rx) = sync_channel(0);
        let flush_logger = logger.clone();
        let flush_path = path.clone();
        let flush_thread = thread::spawn(move || {
            flushed_tx
                .send(flush_logger.flush_path(&flush_path))
                .unwrap();
        });

        assert!(flushed_rx.recv_timeout(Duration::from_millis(50)).is_err());
        drop(live_state);
        flushed_rx
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .unwrap();
        flush_thread.join().unwrap();

        let snapshot = logger.live_log_snapshot_after(&path, 0, 1);
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.dropped, 0);
        assert_eq!(
            snapshot.entries[0].line,
            "token_usage request=7 output_tokens=4\n"
        );
    }

    #[test]
    fn live_log_retention_trims_byte_caps_without_changing_line_order() {
        let store = RuntimeLiveLogStore::default();
        let path = Path::new("bounded-bytes.log");
        let line = "x".repeat(100 * 1024);
        for _ in 0..22 {
            store.append(path, &line).unwrap();
        }
        let snapshot = store.snapshot_after(path, 0, usize::MAX);
        assert_eq!(snapshot.entries.len(), 20);
        assert_eq!(snapshot.dropped, 2);
        assert_eq!(snapshot.entries[0].sequence, 3);
        assert_eq!(snapshot.entries[19].sequence, 22);
    }

    #[test]
    fn live_log_retention_evicts_oldest_global_paths_and_preserves_ties() {
        let store = RuntimeLiveLogStore::default();
        for index in 0..66 {
            store
                .append(Path::new(&format!("bucket-{index:03}.log")), "x")
                .unwrap();
        }
        let state = store.state.lock().unwrap();
        assert_eq!(state.paths.len(), 64);
        assert!(!state.paths.contains_key(Path::new("bucket-000.log")));
        assert!(!state.paths.contains_key(Path::new("bucket-001.log")));
        assert!(state.paths.contains_key(Path::new("bucket-065.log")));
        drop(state);

        // Equal saturated sequences retain path order as the tie-breaker.
        let tied = RuntimeLiveLogStore::default();
        {
            let mut state = tied.state.lock().unwrap();
            state.next_sequence = u64::MAX;
        }
        for index in (0..66).rev() {
            tied.append(Path::new(&format!("tie-{index:03}.log")), "x")
                .unwrap();
        }
        let state = tied.state.lock().unwrap();
        assert_eq!(state.paths.len(), 64);
        assert!(!state.paths.contains_key(Path::new("tie-000.log")));
        assert!(!state.paths.contains_key(Path::new("tie-001.log")));
        assert!(state.paths.contains_key(Path::new("tie-065.log")));
    }

    #[test]
    fn live_log_retention_reduces_global_entry_pressure() {
        let store = RuntimeLiveLogStore::default();
        for index in 0..2049 {
            store
                .append(Path::new(&format!("shard-{}.log", index % 5)), "entry")
                .unwrap();
        }
        let state = store.state.lock().unwrap();
        assert!(state.total_entries <= 2048);
        assert_eq!(state.paths.len(), 4);
        assert!(!state.paths.contains_key(Path::new("shard-4.log")));
        assert_eq!(
            state.total_entries,
            state
                .paths
                .values()
                .map(|path| path.entries.len())
                .sum::<usize>()
        );
        assert_eq!(
            state.total_bytes,
            state.paths.values().map(|path| path.bytes).sum::<usize>()
        );
        drop(state);
        store.append(Path::new("shard-4.log"), "entry").unwrap();
        assert_eq!(store.state.lock().unwrap().paths.len(), 5);
    }

    #[test]
    fn live_log_store_is_bounded_and_keeps_complete_lines() {
        let store = RuntimeLiveLogStore::default();
        let path = Path::new("runtime.log");

        for _ in 0..(DEFAULT_RUNTIME_LIVE_LOG_MAX_ENTRIES + 10) {
            store.append(path, "event\n").unwrap();
        }

        let snapshot = store.snapshot_after(path, 0, usize::MAX);
        assert_eq!(snapshot.entries.len(), DEFAULT_RUNTIME_LIVE_LOG_MAX_ENTRIES);
        assert!(snapshot.entries.iter().all(|entry| entry.line == "event\n"));
        assert_eq!(snapshot.dropped, 10);
    }

    #[test]
    fn live_log_retention_applies_the_global_byte_limit_after_the_exact_bound() {
        let store = RuntimeLiveLogStore::default();
        let line = "x".repeat(128 * 1024);
        for index in 0..4 {
            let name = format!("bytes-{index}.log");
            for _ in 0..16 {
                store.append(Path::new(&name), &line).unwrap();
            }
        }
        assert_eq!(store.state.lock().unwrap().total_bytes, 8 * 1024 * 1024);

        store.append(Path::new("bytes-4.log"), &line).unwrap();
        let state = store.state.lock().unwrap();
        assert!(!state.paths.contains_key(Path::new("bytes-0.log")));
        assert_eq!(state.total_bytes, 6 * 1024 * 1024 + line.len());
    }

    #[test]
    fn live_log_snapshot_pages_oldest_unread_entries_without_skipping() {
        let store = RuntimeLiveLogStore::default();
        let path = Path::new("runtime.log");
        for index in 0..3 {
            store.append(path, &format!("event-{index}\n")).unwrap();
        }

        let first = store.snapshot_after(path, 0, 2);
        assert_eq!(first.entries[0].line, "event-0\n");
        assert_eq!(first.entries[1].line, "event-1\n");
        assert_eq!(first.cursor, first.entries[1].sequence);

        let second = store.snapshot_after(path, first.cursor, 2);
        assert_eq!(second.entries.len(), 1);
        assert_eq!(second.entries[0].line, "event-2\n");

        store.append(Path::new("other.log"), "other\n").unwrap();
        let empty = RuntimeLiveLogSnapshot {
            cursor: second.cursor + 1,
            dropped: 0,
            entries: Vec::new(),
        };
        assert_eq!(store.snapshot_after(path, 0, 0), empty);
        assert_eq!(store.snapshot_after(path, u64::MAX, 2), empty);
        assert_eq!(store.snapshot_after(Path::new("missing.log"), 0, 2), empty);
    }

    #[test]
    fn million_live_events_do_not_grow_memory_without_a_disk_sink() {
        let store = RuntimeLiveLogStore::default();
        let path = Path::new("runtime.log");

        for _ in 0..1_000_000 {
            store.append(path, "load profile busy\n").unwrap();
        }

        let snapshot = store.snapshot_after(path, 0, usize::MAX);
        assert!(snapshot.entries.len() <= DEFAULT_RUNTIME_LIVE_LOG_MAX_ENTRIES);
        assert!(
            snapshot
                .entries
                .iter()
                .all(|entry| entry.line.contains("load"))
        );
    }

    #[test]
    fn live_log_json_tree_preserves_serde_canonical_scalars_keys_and_arrays() {
        let mut value = serde_json::json!({
            "a\n\"雪": ["text\t\r\n\0\"", null, true, false, -9223372036854775808_i64],
            "z": [18446744073709551615_u64, 1.25, 0, {"quote\\key":"東京"}],
            "empty": {},
            "other": [],
        });
        let projected = live_log_clipped_value(&mut value).unwrap();
        let expected = serde_json::to_string(&value).unwrap();
        assert_eq!(projected, expected);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&projected).unwrap(),
            value
        );
        for mut scalar in [
            serde_json::Value::Null,
            serde_json::json!(true),
            serde_json::json!(0),
            serde_json::json!(-5),
            serde_json::json!(1.25),
            serde_json::json!("雪\n\"\\"),
            serde_json::json!([]),
            serde_json::json!({}),
        ] {
            assert_eq!(
                live_log_clipped_value(&mut scalar).unwrap(),
                serde_json::to_string(&scalar).unwrap(),
                "{scalar:?}"
            );
        }
    }

    #[test]
    fn live_log_json_tree_clips_utf8_without_truncating_json_keys() {
        let oversized = format!("{}é{}", "x".repeat(8191), "y".repeat(130_000));
        let long_key = format!("very-large-key-{}", "a".repeat(10_000));
        let mut value = serde_json::json!({
            long_key.clone(): {
                "nested": ["another", {"payload": oversized, "flag": true}],
            },
        });
        let clipped = live_log_clipped_value(&mut value).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&clipped).unwrap();
        assert!(parsed.get(&long_key).is_some(), "keys must not be clipped");
        assert_eq!(
            parsed[&long_key]["nested"][1]["payload"],
            serde_json::json!(format!("{}é …[truncated]", "x".repeat(8191)))
        );
        assert_eq!(parsed[&long_key]["nested"][1]["flag"], true);
        assert!(
            !clipped.contains(&"y".repeat(100)),
            "the original oversized payload suffix must not survive"
        );
    }

    #[test]
    fn oversized_nested_json_clips_array_and_object_strings_at_utf8_boundaries() {
        let store = RuntimeLiveLogStore::default();
        let path = Path::new("runtime.log");
        let ascii = "a".repeat(70_000);
        let unicode = format!("{}é{}", "u".repeat(8 * 1024 - 1), "x".repeat(70_000));
        let value = serde_json::json!({
            "event": "nested",
            "entries": [{"ascii": ascii}, [{"unicode": unicode}]],
        });
        let line = format!("{}\n", serde_json::to_string(&value).unwrap());
        assert!(line.len() > 128 * 1024);
        store.append(path, &line).unwrap();

        let snapshot = store.snapshot_after(path, 0, 1);
        let clipped = serde_json::from_str::<serde_json::Value>(&snapshot.entries[0].line).unwrap();
        assert_eq!(
            clipped["entries"][0]["ascii"].as_str().unwrap(),
            format!("{} …[truncated]", "a".repeat(8 * 1024))
        );
        assert_eq!(
            clipped["entries"][1][0]["unicode"].as_str().unwrap(),
            format!("{}é …[truncated]", "u".repeat(8 * 1024 - 1))
        );
    }

    #[test]
    fn oversized_serialized_json_uses_compact_selected_metadata() {
        let store = RuntimeLiveLogStore::default();
        let path = Path::new("runtime.log");
        let mut value = serde_json::Map::new();
        value.insert(
            "timestamp".to_string(),
            serde_json::json!("2026-01-01T00:00:00Z"),
        );
        value.insert("pid".to_string(), serde_json::json!(42));
        value.insert("event".to_string(), serde_json::json!("e".repeat(70_000)));
        value.insert("extra".to_string(), serde_json::json!("discarded"));
        value.insert(
            "k".repeat(128 * 1024 + 1),
            serde_json::json!("unclipped key"),
        );
        let line = format!("{}\n", serde_json::to_string(&value).unwrap());
        assert!(line.len() > 128 * 1024);
        store.append(path, &line).unwrap();

        let snapshot = store.snapshot_after(path, 0, 1);
        let stored = &snapshot.entries[0].line;
        let compact = serde_json::from_str::<serde_json::Value>(stored).unwrap();
        assert_eq!(
            compact,
            serde_json::json!({
                "timestamp": "2026-01-01T00:00:00Z",
                "pid": 42,
                "event": format!("{} …[truncated]", "e".repeat(8 * 1024)),
                "message": "[live log record truncated]",
            })
        );
    }

    #[test]
    fn compact_live_log_keeps_clipped_selected_values_and_exact_metadata_order() {
        let large_key = "x".repeat(128 * 1024);
        let input = serde_json::json!({
            large_key: true,
            "event": { "detail": "雪".repeat(3_000) },
            "pid": 0,
            "timestamp": null,
        });
        let expected = format!(
            "{{\"event\":{{\"detail\":\"{} …[truncated]\"}},\"message\":\"[live log record truncated]\",\"pid\":0,\"timestamp\":null}}\n",
            "雪".repeat(2_731),
        );
        assert_eq!(bounded_live_log_line(&input.to_string()).unwrap(), expected);
    }

    #[test]
    fn live_log_compact_json_preserves_canonical_order_escapes_and_missing_metadata() {
        let mut value = serde_json::Map::new();
        value.insert("event".to_string(), serde_json::json!("RUN\n雪"));
        value.insert("pid".to_string(), serde_json::json!(0));
        value.insert("timestamp".to_string(), serde_json::Value::Null);
        value.insert("padding_key_".repeat(12_000), serde_json::json!("ignore"));
        let line = serde_json::Value::Object(value);
        let input = format!("{}\n", serde_json::to_string(&line).unwrap());
        assert!(input.len() > 128 * 1024);
        assert_eq!(
            bounded_live_log_json(&input).unwrap(),
            Some(
                concat!(
                    "{\"event\":\"RUN\\n雪\",",
                    "\"message\":\"[live log record truncated]\",",
                    "\"pid\":0,\"timestamp\":null}\n",
                )
                .to_string()
            ),
        );
        let no_metadata = serde_json::json!({
            "padding_key_".repeat(12_000): "unused"
        });
        let input = format!("{}\n", serde_json::to_string(&no_metadata).unwrap());
        assert!(input.len() > 128 * 1024);
        assert_eq!(
            bounded_live_log_json(&input).unwrap(),
            Some("{\"message\":\"[live log record truncated]\"}\n".to_string()),
        );
    }

    #[test]
    fn oversized_ascii_plain_text_keeps_exact_prefix_marker_and_newline() {
        let store = RuntimeLiveLogStore::default();
        let path = Path::new("runtime.log");
        let line = "a".repeat(128 * 1024 + 1);
        store.append(path, &line).unwrap();

        let snapshot = store.snapshot_after(path, 0, 1);
        assert_eq!(
            snapshot.entries[0].line,
            format!("{} …[truncated]\n", "a".repeat(128 * 1024 - 32))
        );
    }

    #[test]
    fn oversized_unicode_plain_text_keeps_codepoint_crossing_prefix_limit() {
        let store = RuntimeLiveLogStore::default();
        let path = Path::new("runtime.log");
        let prefix = "a".repeat(128 * 1024 - 33);
        let line = format!("{prefix}é{}", "tail".repeat(100));
        store.append(path, &line).unwrap();

        let snapshot = store.snapshot_after(path, 0, 1);
        assert_eq!(
            snapshot.entries[0].line,
            format!("{prefix}é …[truncated]\n")
        );
    }

    #[test]
    fn within_boundary_live_log_line_is_passed_through_exactly() {
        let store = RuntimeLiveLogStore::default();
        let path = Path::new("runtime.log");
        let line = "x".repeat(128 * 1024);
        store.append(path, &line).unwrap();

        let snapshot = store.snapshot_after(path, 0, 1);
        assert_eq!(snapshot.entries[0].line, line);
    }

    #[test]
    fn within_boundary_non_json_text_preserves_original_newlines() {
        let store = RuntimeLiveLogStore::default();
        let path = Path::new("runtime.log");
        let line = "plain log\n\n";
        store.append(path, line).unwrap();

        let snapshot = store.snapshot_after(path, 0, 1);
        assert_eq!(snapshot.entries[0].line, line);
    }
}
