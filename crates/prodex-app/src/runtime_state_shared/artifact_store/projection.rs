use super::super::{
    RUNTIME_SMART_CONTEXT_MAX_REPO_MAP_ENTRIES,
    RUNTIME_SMART_CONTEXT_REPO_MAP_PREWARM_SCHEMA_VERSION, RuntimeSmartContextArtifactRepoMapKey,
    runtime_smart_context_insert_repo_map_entry,
    runtime_smart_context_push_projection_source_ranges,
    runtime_smart_context_repo_map_first_path_range,
    runtime_smart_context_repo_map_module_from_path, runtime_smart_context_repo_map_nearest_path,
    runtime_smart_context_repo_map_paths, runtime_smart_context_repo_map_symbol_kind,
    runtime_smart_context_repo_map_symbol_module,
};
use super::{
    RuntimeSmartContextArtifactProjectionPrewarm, RuntimeSmartContextArtifactRepoMap,
    RuntimeSmartContextArtifactRepoMapEntry, RuntimeSmartContextArtifactRepoMapEntryKind,
    RuntimeSmartContextArtifactStore,
};
use std::collections::BTreeMap;
use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuntimeSmartContextArtifactProjectionKind {
    Repo,
    Symbol,
}

impl RuntimeSmartContextArtifactProjectionKind {
    fn includes_paths(self) -> bool {
        self == Self::Repo
    }
}

impl RuntimeSmartContextArtifactStore {
    #[cfg(test)]
    pub(crate) fn repo_map_projection(&self, limit: usize) -> RuntimeSmartContextArtifactRepoMap {
        self.map_projection_from_prewarm_or_build(
            limit,
            self.repo_map_prewarm.as_ref(),
            RuntimeSmartContextArtifactProjectionKind::Repo,
        )
    }

    #[cfg(test)]
    pub(crate) fn symbol_map_projection(&self, limit: usize) -> RuntimeSmartContextArtifactRepoMap {
        self.map_projection_from_prewarm_or_build(
            limit,
            self.symbol_map_prewarm.as_ref(),
            RuntimeSmartContextArtifactProjectionKind::Symbol,
        )
    }

    #[cfg(test)]
    fn map_projection_from_prewarm_or_build(
        &self,
        limit: usize,
        prewarm: Option<&RuntimeSmartContextArtifactProjectionPrewarm>,
        projection_kind: RuntimeSmartContextArtifactProjectionKind,
    ) -> RuntimeSmartContextArtifactRepoMap {
        let limit = limit.min(RUNTIME_SMART_CONTEXT_MAX_REPO_MAP_ENTRIES);
        if limit == 0 {
            return RuntimeSmartContextArtifactRepoMap {
                complete: self.artifacts.is_empty(),
                entries: Vec::new(),
            };
        }

        if let Some(prewarm) = prewarm
            && Self::projection_prewarm_valid_for_source(prewarm, &self.projection_source_hash())
        {
            let projection = &prewarm.projection;
            return RuntimeSmartContextArtifactRepoMap {
                complete: projection.complete && projection.entries.len() <= limit,
                entries: projection.entries.iter().take(limit).cloned().collect(),
            };
        }

        self.build_map_projection(limit, projection_kind)
    }

    fn build_map_projection(
        &self,
        limit: usize,
        projection_kind: RuntimeSmartContextArtifactProjectionKind,
    ) -> RuntimeSmartContextArtifactRepoMap {
        let mut entries = BTreeMap::<
            RuntimeSmartContextArtifactRepoMapKey,
            RuntimeSmartContextArtifactRepoMapEntry,
        >::new();
        let mut complete = true;
        let mut artifacts = self.artifacts.values().collect::<Vec<_>>();
        artifacts.sort_by(|left, right| {
            right
                .order
                .cmp(&left.order)
                .then_with(|| left.id.cmp(&right.id))
        });
        for artifact in artifacts {
            let Some(line_index) = artifact.line_index.as_ref() else {
                complete = false;
                continue;
            };
            complete &= line_index.semantic_complete && line_index.symbol_complete;

            let Some(paths) = runtime_smart_context_repo_map_paths(line_index) else {
                complete = false;
                continue;
            };
            let primary_path = (paths.len() == 1).then(|| paths[0]);
            if projection_kind.includes_paths() {
                for path in paths {
                    let Ok(module) = runtime_smart_context_repo_map_module_from_path(Some(path))
                    else {
                        complete = false;
                        continue;
                    };
                    let first_path_range =
                        runtime_smart_context_repo_map_first_path_range(line_index, path);
                    runtime_smart_context_insert_repo_map_entry(
                        &mut entries,
                        RuntimeSmartContextArtifactRepoMapEntry {
                            kind: RuntimeSmartContextArtifactRepoMapEntryKind::Path,
                            module,
                            symbol: None,
                            code: None,
                            line: first_path_range.and_then(|range| {
                                range.line.or(range.new_start).or(range.old_start)
                            }),
                            path: Some(path.to_owned()),
                            artifact_id: artifact.id.clone(),
                            order: artifact.order,
                            range_start: first_path_range.map_or(0, |range| range.start),
                            range_end: first_path_range.map_or(0, |range| range.end),
                        },
                    );
                }
            }

            for range in &line_index.symbol_ranges {
                let Some(symbol) = range.symbol.clone() else {
                    continue;
                };
                let Ok(kind) = runtime_smart_context_repo_map_symbol_kind(range) else {
                    complete = false;
                    continue;
                };
                let path = runtime_smart_context_repo_map_nearest_path(
                    line_index,
                    range.start,
                    &mut complete,
                )
                .or(primary_path);
                let Ok(module) = runtime_smart_context_repo_map_symbol_module(kind, path, &symbol)
                else {
                    complete = false;
                    continue;
                };
                runtime_smart_context_insert_repo_map_entry(
                    &mut entries,
                    RuntimeSmartContextArtifactRepoMapEntry {
                        kind,
                        module,
                        symbol: Some(symbol),
                        code: None,
                        line: range.line,
                        path: path.map(str::to_owned),
                        artifact_id: artifact.id.clone(),
                        order: artifact.order,
                        range_start: range.start,
                        range_end: range.end,
                    },
                );
            }

            for range in &line_index.error_ranges {
                let Some(code) = range.code.clone() else {
                    continue;
                };
                let path = runtime_smart_context_repo_map_nearest_path(
                    line_index,
                    range.start,
                    &mut complete,
                )
                .or(primary_path);
                let Ok(module) = runtime_smart_context_repo_map_module_from_path(path) else {
                    complete = false;
                    continue;
                };
                runtime_smart_context_insert_repo_map_entry(
                    &mut entries,
                    RuntimeSmartContextArtifactRepoMapEntry {
                        kind: RuntimeSmartContextArtifactRepoMapEntryKind::Error,
                        module,
                        symbol: None,
                        code: Some(code),
                        line: Some(range.start),
                        path: path.map(str::to_owned),
                        artifact_id: artifact.id.clone(),
                        order: artifact.order,
                        range_start: range.start,
                        range_end: range.end,
                    },
                );
            }
        }

        let mut entries = entries.into_values().collect::<Vec<_>>();
        if entries.len() > limit {
            entries.truncate(limit);
            complete = false;
        }

        RuntimeSmartContextArtifactRepoMap { complete, entries }
    }

    pub(in crate::runtime_state_shared::artifact_store) fn refresh_prewarmed_projections(
        &mut self,
    ) {
        let source_hash = self.projection_source_hash();
        let repo_valid = self.repo_map_prewarm.as_ref().is_some_and(|prewarm| {
            Self::projection_prewarm_valid_for_source(prewarm, &source_hash)
        });
        if !repo_valid {
            self.repo_map_prewarm = Some(RuntimeSmartContextArtifactProjectionPrewarm {
                schema_version: RUNTIME_SMART_CONTEXT_REPO_MAP_PREWARM_SCHEMA_VERSION,
                source_hash: source_hash.clone(),
                limit: RUNTIME_SMART_CONTEXT_MAX_REPO_MAP_ENTRIES,
                projection: self.build_map_projection(
                    RUNTIME_SMART_CONTEXT_MAX_REPO_MAP_ENTRIES,
                    RuntimeSmartContextArtifactProjectionKind::Repo,
                ),
            });
        }

        let symbol_valid = self.symbol_map_prewarm.as_ref().is_some_and(|prewarm| {
            Self::projection_prewarm_valid_for_source(prewarm, &source_hash)
        });
        if !symbol_valid {
            self.symbol_map_prewarm = Some(RuntimeSmartContextArtifactProjectionPrewarm {
                schema_version: RUNTIME_SMART_CONTEXT_REPO_MAP_PREWARM_SCHEMA_VERSION,
                source_hash,
                limit: RUNTIME_SMART_CONTEXT_MAX_REPO_MAP_ENTRIES,
                projection: self.build_map_projection(
                    RUNTIME_SMART_CONTEXT_MAX_REPO_MAP_ENTRIES,
                    RuntimeSmartContextArtifactProjectionKind::Symbol,
                ),
            });
        }
    }

    fn projection_prewarm_valid_for_source(
        prewarm: &RuntimeSmartContextArtifactProjectionPrewarm,
        source_hash: &str,
    ) -> bool {
        prewarm.schema_version == RUNTIME_SMART_CONTEXT_REPO_MAP_PREWARM_SCHEMA_VERSION
            && prewarm.limit >= RUNTIME_SMART_CONTEXT_MAX_REPO_MAP_ENTRIES
            && prewarm.source_hash == source_hash
    }

    fn projection_source_hash(&self) -> String {
        let mut source = String::new();
        let _ = writeln!(
            source,
            "schema={}",
            RUNTIME_SMART_CONTEXT_REPO_MAP_PREWARM_SCHEMA_VERSION
        );
        for artifact in self.artifacts.values() {
            let _ = writeln!(
                source,
                "artifact\t{}\t{}\t{}\t{}",
                artifact.id, artifact.content_hash, artifact.byte_len, artifact.order
            );
            let Some(line_index) = artifact.line_index.as_ref() else {
                source.push_str("line_index\tmissing\n");
                continue;
            };
            let _ = writeln!(
                source,
                "line_index\t{}\t{}\t{}\t{}\t{}",
                line_index.semantic_schema_version,
                line_index.complete,
                line_index.semantic_complete,
                line_index.symbol_complete,
                line_index.command_kind.as_deref().unwrap_or_default()
            );
            runtime_smart_context_push_projection_source_ranges(
                &mut source,
                "file",
                &line_index.file_location_ranges,
            );
            runtime_smart_context_push_projection_source_ranges(
                &mut source,
                "diff",
                &line_index.diff_hunk_ranges,
            );
            runtime_smart_context_push_projection_source_ranges(
                &mut source,
                "test",
                &line_index.test_failure_ranges,
            );
            runtime_smart_context_push_projection_source_ranges(
                &mut source,
                "error",
                &line_index.error_ranges,
            );
            runtime_smart_context_push_projection_source_ranges(
                &mut source,
                "symbol",
                &line_index.symbol_ranges,
            );
        }
        runtime_proxy_crate::smart_context_hash_text(&source)
    }
}

#[cfg(test)]
mod projection_order_tests {
    use super::*;

    #[test]
    fn repo_map_projection_prioritizes_latest_artifact_over_id_sort() {
        let mut store = RuntimeSmartContextArtifactStore::default();
        let alpha = store
            .insert_text("src/shared.rs:1:1\nfn first_symbol() {}\n")
            .unwrap();
        let beta = store
            .insert_text("src/shared.rs:1:1\nfn second_symbol() {}\n")
            .unwrap();
        assert_ne!(alpha.id, beta.id);
        store.artifacts.get_mut(&alpha.id).unwrap().order = 100;
        store.artifacts.get_mut(&beta.id).unwrap().order = 10;
        store.repo_map_prewarm = None;
        let map = store.repo_map_projection(64);
        assert!(
            map.entries.iter().any(|entry| {
                entry.kind == RuntimeSmartContextArtifactRepoMapEntryKind::Path
                    && entry.path.as_deref() == Some("src/shared.rs")
                    && entry.artifact_id == alpha.id
            }),
            "most recent artifact must win the path projection",
        );
        store.artifacts.get_mut(&alpha.id).unwrap().order = 10;
        store.artifacts.get_mut(&beta.id).unwrap().order = 100;
        store.repo_map_prewarm = None;
        let map = store.repo_map_projection(64);
        assert!(map.entries.iter().any(|entry| {
            entry.kind == RuntimeSmartContextArtifactRepoMapEntryKind::Path
                && entry.path.as_deref() == Some("src/shared.rs")
                && entry.artifact_id == beta.id
        }));
    }

    #[test]
    fn repo_map_projection_tie_breaks_equal_order_by_artifact_id() {
        let mut store = RuntimeSmartContextArtifactStore::default();
        let first = store
            .insert_text("src/shared.rs:1:1\npub fn one() {}\n")
            .unwrap();
        let second = store
            .insert_text("src/shared.rs:1:1\npub fn two() {}\n")
            .unwrap();
        store.artifacts.get_mut(&first.id).unwrap().order = 100;
        store.artifacts.get_mut(&second.id).unwrap().order = 100;
        store.repo_map_prewarm = None;
        store.symbol_map_prewarm = None;
        let expected = first.id.min(second.id);
        let repo = store.repo_map_projection(64);
        assert!(repo.entries.iter().any(|entry| {
            entry.kind == RuntimeSmartContextArtifactRepoMapEntryKind::Path
                && entry.path.as_deref() == Some("src/shared.rs")
                && entry.artifact_id == expected
        }));
        let symbols = store.symbol_map_projection(64);
        assert!(!symbols.entries.is_empty());
    }
}
