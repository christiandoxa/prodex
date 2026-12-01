#[cfg(test)]
mod tests {
    use crate::runtime_state_shared::{
        RUNTIME_SMART_CONTEXT_SEMANTIC_SCHEMA_VERSION, RuntimeSmartContextArtifactStore,
    };
    use crate::test_support::TestTempDir;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn runtime_smart_context_artifact_json_without_line_index_still_loads() {
        let text = "error: old failure\nsrc/main.rs:22:5";
        let content_hash = runtime_proxy_crate::smart_context_hash_text(text);
        let mut artifacts = serde_json::Map::new();
        artifacts.insert(
            content_hash.clone(),
            serde_json::json!({
                "id": content_hash.clone(),
                "byte_len": text.len(),
                "content_hash": runtime_proxy_crate::smart_context_hash_text(text),
                "text": text,
                "sequence": 1
            }),
        );
        let raw = serde_json::json!({
            "artifacts": artifacts,
            "total_bytes": text.len()
        });

        let mut store: RuntimeSmartContextArtifactStore =
            serde_json::from_value(raw).expect("legacy artifact store should deserialize");

        assert_eq!(store.get_text(&content_hash).as_deref(), Some(text));
        assert!(store.line_index(&content_hash).is_none());
        assert!(store.chunk_index(&content_hash).is_none());

        store
            .insert_text(text)
            .expect("matching legacy artifact should refresh metadata");

        assert!(
            store
                .line_index(&content_hash)
                .is_some_and(|index| index.complete)
        );
        assert!(
            store
                .chunk_index(&content_hash)
                .is_some_and(|index| index.complete)
        );
        assert_eq!(store.get_text(&content_hash).as_deref(), Some(text));
    }

    #[test]
    fn runtime_smart_context_artifact_store_migrates_legacy_fnv_identity() {
        let path = smart_context_artifact_temp_path("legacy-fnv-migration");
        remove_smart_context_artifact_temp_files(&path);
        let legacy_id = "sc:8ac625bb85ed202b";
        fs::write(
            &path,
            serde_json::json!({
                "schema_version": 1,
                "artifacts": {
                    (legacy_id): {
                        "id": legacy_id,
                        "byte_len": 5,
                        "content_hash": legacy_id,
                        "text": "alpha",
                        "sequence": 7
                    }
                },
                "total_bytes": 5
            })
            .to_string(),
        )
        .unwrap();

        let store = RuntimeSmartContextArtifactStore::load_from_path(&path);
        let strong_id = runtime_proxy_crate::smart_context_hash_text("alpha");

        assert_eq!(store.schema_version, 3);
        assert_eq!(store.get_text(&strong_id).as_deref(), Some("alpha"));
        assert_eq!(store.get_text(legacy_id).as_deref(), Some("alpha"));
        assert!(!store.artifacts.contains_key(legacy_id));
        remove_smart_context_artifact_temp_files(&path);
    }

    #[test]
    fn artifact_store_recovers_from_out_of_range_persisted_chunk_byte_length() {
        let directory = TestTempDir::new("artifact-chunk-size");
        let path = directory.path().join("artifacts.json");
        let text = "synthetic artifact";
        let id = runtime_proxy_crate::smart_context_hash_text(text);
        fs::write(
            &path,
            serde_json::json!({
                "schema_version": 3,
                "total_bytes": text.len(),
                "artifacts": {
                    (&id): {
                        "id": id,
                        "content_hash": id,
                        "byte_len": text.len(),
                        "text": text,
                        "order": 1,
                        "line_index": {
                            "semantic_schema_version": RUNTIME_SMART_CONTEXT_SEMANTIC_SCHEMA_VERSION,
                            "semantic_complete": true,
                            "symbol_complete": true,
                            "file_location_ranges": [{
                                "start": 1,
                                "end": 1,
                                "byte_len": usize::MAX,
                                "content_hash": id,
                                "text": text,
                            }],
                        },
                    },
                },
            })
            .to_string(),
        )
        .unwrap();

        let loaded = RuntimeSmartContextArtifactStore::load_from_path(&path);
        assert_eq!(loaded.get_text(&id).as_deref(), Some(text));
        let index = loaded.chunk_index(&id).unwrap();
        assert!(!index.complete);
        assert_eq!(index.chunks.len(), 1);
        assert_eq!(index.chunks[0].kind, "window");
        assert_eq!(index.chunks[0].byte_len, text.len());
    }

    #[test]
    fn artifact_projection_keeps_healthy_entries_when_persisted_names_are_oversized() {
        let directory = TestTempDir::new("artifact-projection-size");
        let path = directory.path().join("artifacts.json");
        let text = "synthetic artifact";
        let id = runtime_proxy_crate::smart_context_hash_text(text);
        let oversized = "x".repeat(4 * 1024 * 1024 + 1);
        let healthy_path = "src/healthy.rs";
        let range = |line, path: Option<&str>, label: Option<&str>, symbol: Option<&str>| {
            let source = "fn healthy() {}";
            serde_json::json!({
                "start": line,
                "end": line,
                "line": line,
                "byte_len": source.len(),
                "content_hash": runtime_proxy_crate::smart_context_hash_text(source),
                "text": source,
                "path": path,
                "label": label,
                "symbol": symbol,
            })
        };
        fs::write(
            &path,
            serde_json::json!({
                "schema_version": 3,
                "total_bytes": text.len(),
                "artifacts": {
                    (&id): {
                        "id": id,
                        "content_hash": id,
                        "byte_len": text.len(),
                        "text": text,
                        "order": 1,
                        "line_index": {
                            "semantic_schema_version": RUNTIME_SMART_CONTEXT_SEMANTIC_SCHEMA_VERSION,
                            "semantic_complete": true,
                            "symbol_complete": true,
                            "file_location_ranges": [
                                range(1, Some(healthy_path), None, None),
                                range(20, Some(&oversized), None, None),
                            ],
                            "symbol_ranges": [
                                range(1, None, Some("symbol"), Some("healthy")),
                                range(1, None, Some(&oversized), Some("oversized-label")),
                                range(20, None, Some("symbol"), Some("oversized-path")),
                            ],
                        },
                    },
                },
            })
            .to_string(),
        )
        .unwrap();

        let loaded = RuntimeSmartContextArtifactStore::load_from_path(&path);
        assert_eq!(loaded.get_text(&id).as_deref(), Some(text));
        let map = loaded.repo_map_projection(32);
        assert!(!map.complete);
        assert_eq!(map.entries.len(), 2);
        assert!(map.entries.iter().all(|entry| {
            entry.path.as_deref() == Some(healthy_path)
                && entry.module.as_deref() == Some("healthy")
        }));
        assert!(
            map.entries
                .iter()
                .any(|entry| entry.symbol.as_deref() == Some("healthy"))
        );
    }

    #[test]
    fn oversized_semantic_input_preserves_the_independent_symbol_index() {
        let directory = TestTempDir::new("artifact-semantic-input-size");
        let path = directory.path().join("artifacts.json");
        for (padding, semantic_available) in [(1024 * 1024, true), (4 * 1024 * 1024, false)] {
            let text = format!(
                "fn healthy_symbol() {{}}\n --> src/healthy.rs:3:4\n// {}",
                "x".repeat(padding)
            );
            let id = runtime_proxy_crate::smart_context_hash_text(&text);
            fs::write(
                &path,
                serde_json::json!({
                    "schema_version": 3,
                    "total_bytes": text.len(),
                    "artifacts": {
                        (&id): {
                            "id": id,
                            "content_hash": id,
                            "byte_len": text.len(),
                            "text": text,
                            "order": 1,
                        },
                    },
                })
                .to_string(),
            )
            .unwrap();

            let loaded = RuntimeSmartContextArtifactStore::load_from_path(&path);
            assert_eq!(loaded.get_text(&id).as_deref(), Some(text.as_str()));
            let index = loaded.line_index(&id).unwrap();
            assert!(!index.complete);
            assert!(index.critical_ranges.is_empty());
            assert_eq!(index.semantic_complete, semantic_available);
            assert_eq!(
                index.file_location_ranges.len(),
                usize::from(semantic_available)
            );
            if let Some(location) = index.file_location_ranges.first() {
                assert_eq!(location.path.as_deref(), Some("src/healthy.rs"));
                assert_eq!((location.line, location.column), (Some(3), Some(4)));
                assert_eq!((location.old_count, location.new_count), (Some(0), Some(0)));
            }
            assert!(index.symbol_complete);
            assert_eq!(index.symbol_ranges.len(), 1);
            assert_eq!(
                index.symbol_ranges[0].symbol.as_deref(),
                Some("healthy_symbol")
            );
        }
    }

    fn smart_context_artifact_temp_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock after epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "prodex-app-smart-context-artifacts-{name}-{}-{nanos}.json",
            std::process::id()
        ))
    }

    fn remove_smart_context_artifact_temp_files(path: &Path) {
        let _ = fs::remove_file(path);
        let _ = fs::remove_file(crate::runtime_store::json_lock_file_path(path));
    }
}
