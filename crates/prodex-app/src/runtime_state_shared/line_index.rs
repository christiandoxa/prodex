use super::{
    RUNTIME_SMART_CONTEXT_CHUNK_WINDOW_LINES, RUNTIME_SMART_CONTEXT_MAX_CHUNK_FINGERPRINTS,
    RUNTIME_SMART_CONTEXT_MAX_DUPLICATE_CHUNK_FINGERPRINTS,
    RUNTIME_SMART_CONTEXT_MAX_DUPLICATE_CHUNK_OCCURRENCES,
    RUNTIME_SMART_CONTEXT_MAX_LINE_INDEX_EXCERPT_BYTES,
    RUNTIME_SMART_CONTEXT_MAX_LINE_INDEX_RANGES, RUNTIME_SMART_CONTEXT_SEMANTIC_SCHEMA_VERSION,
    RuntimeSmartContextArtifactChunkFingerprint, RuntimeSmartContextArtifactChunkIndex,
    RuntimeSmartContextArtifactChunkOccurrence,
    RuntimeSmartContextArtifactDuplicateChunkFingerprint, RuntimeSmartContextArtifactLineIndex,
    RuntimeSmartContextArtifactLineRange, RuntimeSmartContextArtifactRepoMap,
    RuntimeSmartContextArtifactRepoMapEntry, RuntimeSmartContextArtifactRepoMapEntryKind,
    RuntimeSmartContextArtifactRepoMapKey, RuntimeSmartContextArtifactSemanticLineRange,
    runtime_smart_context_artifact_semantic_line_index, runtime_smart_context_bounded_string,
    runtime_smart_context_line_excerpt,
};
use std::collections::{BTreeMap, btree_map::Entry};
use std::fmt::Write as _;

pub(super) fn runtime_smart_context_artifact_line_index(
    text: &str,
) -> RuntimeSmartContextArtifactLineIndex {
    let mut ranges = prodex_context::critical_signal_lost_line_ranges_with_options(
        text,
        "",
        prodex_context::CriticalSignalLineRangeOptions {
            context_lines: 1,
            max_ranges: RUNTIME_SMART_CONTEXT_MAX_LINE_INDEX_RANGES.saturating_add(1),
            max_range_lines: 6,
        },
    );
    let complete = ranges.len() <= RUNTIME_SMART_CONTEXT_MAX_LINE_INDEX_RANGES;
    ranges.truncate(RUNTIME_SMART_CONTEXT_MAX_LINE_INDEX_RANGES);

    let lines = text.lines().collect::<Vec<_>>();
    let mut indexed_ranges = Vec::new();
    let mut index_complete = complete;
    for range in ranges {
        if range.start == 0 || range.start > lines.len() || range.end < range.start {
            index_complete = false;
            continue;
        }
        let end = range.end.min(lines.len());
        let excerpt = lines[range.start - 1..end].join("\n");
        if excerpt.len() > RUNTIME_SMART_CONTEXT_MAX_LINE_INDEX_EXCERPT_BYTES {
            index_complete = false;
            continue;
        }
        indexed_ranges.push(RuntimeSmartContextArtifactLineRange {
            start: range.start,
            end,
            byte_len: excerpt.len(),
            content_hash: runtime_proxy_crate::smart_context_hash_text(&excerpt),
            text: excerpt,
        });
    }

    let semantic_index = runtime_smart_context_artifact_semantic_line_index(text, &lines);

    RuntimeSmartContextArtifactLineIndex {
        complete: index_complete,
        semantic_schema_version: RUNTIME_SMART_CONTEXT_SEMANTIC_SCHEMA_VERSION,
        semantic_complete: semantic_index.complete && semantic_index.symbol_complete,
        symbol_complete: semantic_index.symbol_complete,
        critical_ranges: indexed_ranges,
        file_location_ranges: semantic_index.file_location_ranges,
        diff_hunk_ranges: semantic_index.diff_hunk_ranges,
        test_failure_ranges: semantic_index.test_failure_ranges,
        error_ranges: semantic_index.error_ranges,
        symbol_ranges: semantic_index.symbol_ranges,
        command_kind: semantic_index.command_kind.clone(),
    }
}

pub(super) fn runtime_smart_context_artifact_line_index_needs_refresh(
    line_index: Option<&RuntimeSmartContextArtifactLineIndex>,
) -> bool {
    match line_index {
        Some(line_index) => {
            line_index.semantic_schema_version < RUNTIME_SMART_CONTEXT_SEMANTIC_SCHEMA_VERSION
        }
        None => true,
    }
}

pub(super) fn runtime_smart_context_artifact_chunk_index(
    text: &str,
    line_index: &RuntimeSmartContextArtifactLineIndex,
) -> RuntimeSmartContextArtifactChunkIndex {
    let lines = text.lines().collect::<Vec<_>>();
    let mut chunks = Vec::new();
    let mut complete = line_index.semantic_complete && line_index.symbol_complete;

    for range in &line_index.file_location_ranges {
        runtime_smart_context_push_chunk_fingerprint(&mut chunks, &mut complete, "file", range);
    }
    for range in &line_index.diff_hunk_ranges {
        runtime_smart_context_push_chunk_fingerprint(&mut chunks, &mut complete, "diff", range);
    }
    for range in &line_index.test_failure_ranges {
        runtime_smart_context_push_chunk_fingerprint(&mut chunks, &mut complete, "test", range);
    }
    for range in &line_index.error_ranges {
        runtime_smart_context_push_chunk_fingerprint(&mut chunks, &mut complete, "error", range);
    }
    for range in &line_index.symbol_ranges {
        runtime_smart_context_push_chunk_fingerprint(&mut chunks, &mut complete, "symbol", range);
    }

    if chunks.is_empty() {
        runtime_smart_context_push_window_chunk_fingerprints(&mut chunks, &mut complete, &lines);
    }

    let (duplicate_chunks, duplicate_metadata_complete) =
        runtime_smart_context_duplicate_chunk_fingerprints(&chunks);
    RuntimeSmartContextArtifactChunkIndex {
        complete: complete && duplicate_metadata_complete,
        chunks,
        duplicate_chunks,
    }
}

pub(super) fn runtime_smart_context_push_chunk_fingerprint(
    chunks: &mut Vec<RuntimeSmartContextArtifactChunkFingerprint>,
    complete: &mut bool,
    kind: &str,
    range: &RuntimeSmartContextArtifactSemanticLineRange,
) {
    if chunks.len() >= RUNTIME_SMART_CONTEXT_MAX_CHUNK_FINGERPRINTS
        || range.byte_len != range.text.len()
        || range.content_hash != runtime_proxy_crate::smart_context_hash_text(&range.text)
    {
        *complete = false;
        return;
    }
    chunks.push(RuntimeSmartContextArtifactChunkFingerprint {
        start: range.start,
        end: range.end,
        byte_len: range.byte_len,
        content_hash: range.content_hash.clone(),
        kind: kind.to_string(),
        label: range.label.clone(),
        path: range.path.clone(),
        code: range.code.clone(),
        symbol: range.symbol.clone(),
    });
}

pub(super) fn runtime_smart_context_push_window_chunk_fingerprints(
    chunks: &mut Vec<RuntimeSmartContextArtifactChunkFingerprint>,
    complete: &mut bool,
    lines: &[&str],
) {
    let mut start = 1usize;
    while start <= lines.len() {
        if chunks.len() >= RUNTIME_SMART_CONTEXT_MAX_CHUNK_FINGERPRINTS {
            *complete = false;
            return;
        }
        let end = (start + RUNTIME_SMART_CONTEXT_CHUNK_WINDOW_LINES - 1).min(lines.len());
        let Some(text) = runtime_smart_context_line_excerpt(lines, start, end) else {
            *complete = false;
            start = end.saturating_add(1);
            continue;
        };
        chunks.push(RuntimeSmartContextArtifactChunkFingerprint {
            start,
            end,
            byte_len: text.len(),
            content_hash: runtime_proxy_crate::smart_context_hash_text(&text),
            kind: "window".to_string(),
            label: None,
            path: None,
            code: None,
            symbol: None,
        });
        start = end.saturating_add(1);
    }
}

pub(super) fn runtime_smart_context_duplicate_chunk_fingerprints(
    chunks: &[RuntimeSmartContextArtifactChunkFingerprint],
) -> (
    Vec<RuntimeSmartContextArtifactDuplicateChunkFingerprint>,
    bool,
) {
    const MAX_DUPLICATE_CHUNK_INPUTS: usize = 65_536;
    if chunks.len() > MAX_DUPLICATE_CHUNK_INPUTS
        || chunks
            .iter()
            .any(|chunk| i64::try_from(chunk.byte_len).is_err())
    {
        return (Vec::new(), false);
    }

    let mut ordered = chunks.iter().collect::<Vec<_>>();
    ordered.sort_by(|left, right| {
        left.content_hash
            .cmp(&right.content_hash)
            .then_with(|| left.byte_len.cmp(&right.byte_len))
    });
    let mut duplicates = Vec::new();
    let mut complete = true;
    for occurrences in ordered.chunk_by(|left, right| {
        left.content_hash == right.content_hash && left.byte_len == right.byte_len
    }) {
        if occurrences.len() < 2 {
            continue;
        }
        if duplicates.len() == RUNTIME_SMART_CONTEXT_MAX_DUPLICATE_CHUNK_FINGERPRINTS {
            complete = false;
            break;
        }
        complete &= occurrences.len() <= RUNTIME_SMART_CONTEXT_MAX_DUPLICATE_CHUNK_OCCURRENCES;
        let first = occurrences[0];
        duplicates.push(RuntimeSmartContextArtifactDuplicateChunkFingerprint {
            byte_len: first.byte_len,
            content_hash: first.content_hash.clone(),
            occurrence_count: occurrences.len(),
            occurrences: occurrences
                .iter()
                .take(RUNTIME_SMART_CONTEXT_MAX_DUPLICATE_CHUNK_OCCURRENCES)
                .map(|chunk| RuntimeSmartContextArtifactChunkOccurrence {
                    start: chunk.start,
                    end: chunk.end,
                    kind: chunk.kind.clone(),
                })
                .collect(),
        });
    }
    (duplicates, complete)
}

pub(super) fn runtime_smart_context_limited_repo_map(
    mut repo_map: RuntimeSmartContextArtifactRepoMap,
    limit: usize,
) -> RuntimeSmartContextArtifactRepoMap {
    if repo_map.entries.len() > limit {
        repo_map.entries.truncate(limit);
        repo_map.complete = false;
    }
    repo_map
}

pub(super) fn runtime_smart_context_push_projection_source_ranges(
    source: &mut String,
    kind: &str,
    ranges: &[RuntimeSmartContextArtifactSemanticLineRange],
) {
    for range in ranges {
        let _ = writeln!(
            source,
            "{kind}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            range.start,
            range.end,
            range.content_hash,
            range.label.as_deref().unwrap_or_default(),
            range.path.as_deref().unwrap_or_default(),
            range.line.unwrap_or_default(),
            range.column.unwrap_or_default(),
            range.old_start.unwrap_or_default(),
            range.new_start.unwrap_or_default(),
            range.code.as_deref().unwrap_or_default(),
            range.symbol.as_deref().unwrap_or_default(),
            range.old_count.unwrap_or_default(),
            range.new_count.unwrap_or_default()
        );
    }
}

fn repo_map_path_ranges(
    line_index: &RuntimeSmartContextArtifactLineIndex,
) -> Option<impl Iterator<Item = &RuntimeSmartContextArtifactSemanticLineRange>> {
    const MAX_PATH_RANGES: usize = 1_048_576;
    let file = &line_index.file_location_ranges;
    let diff = &line_index.diff_hunk_ranges;
    (file.len().saturating_add(diff.len()) <= MAX_PATH_RANGES).then(|| file.iter().chain(diff))
}

pub(super) fn runtime_smart_context_repo_map_paths(
    line_index: &RuntimeSmartContextArtifactLineIndex,
) -> Option<Vec<&str>> {
    let mut paths = repo_map_path_ranges(line_index)?
        .filter_map(|range| range.path.as_deref())
        .filter(|path| !path.trim().is_empty())
        .collect::<Vec<_>>();
    // Keep the first original range when path strings compare equal.
    paths.sort();
    paths.dedup();
    Some(paths)
}

pub(super) fn runtime_smart_context_repo_map_first_path_range<'a>(
    line_index: &'a RuntimeSmartContextArtifactLineIndex,
    path: &str,
) -> Option<&'a RuntimeSmartContextArtifactSemanticLineRange> {
    repo_map_path_ranges(line_index)?.find(|range| range.path.as_deref() == Some(path))
}

pub(super) fn runtime_smart_context_repo_map_nearest_path<'a>(
    line_index: &'a RuntimeSmartContextArtifactLineIndex,
    line: usize,
    complete: &mut bool,
) -> Option<&'a str> {
    let Some(ranges) = repo_map_path_ranges(line_index) else {
        *complete = false;
        return None;
    };
    if i64::try_from(line).is_err() {
        *complete = false;
        return None;
    }
    ranges
        .filter_map(|range| {
            let path = range.path.as_deref()?;
            if range.end < range.start || i64::try_from(range.end).is_err() {
                *complete = false;
                return None;
            }
            let distance = if (range.start..=range.end).contains(&line) {
                0
            } else {
                range.start.abs_diff(line).min(range.end.abs_diff(line))
            };
            Some((distance, range.start, path))
        })
        .min_by_key(|&(distance, start, _)| (distance, start))
        .map(|(_, _, path)| path)
}

const REPO_MAP_INPUT_LIMIT: usize = 4 * 1024 * 1024;
const REPO_MODULE_BYTES_LIMIT: usize = 512;

#[derive(Debug)]
pub(super) struct RepoMapInputTooLong;

fn repo_symbol_is_module_like(text: &str) -> bool {
    let Some(line) = text
        .lines()
        .map(str::trim_start)
        .find(|line| !line.is_empty() && !line.starts_with(['#', '@']) && !line.starts_with("//"))
    else {
        return false;
    };
    let line = ["pub(crate) ", "pub(super) ", "pub "]
        .into_iter()
        .find_map(|prefix| line.strip_prefix(prefix))
        .unwrap_or(line);
    let line = ["export default ", "export ", "async "]
        .into_iter()
        .find_map(|prefix| line.strip_prefix(prefix))
        .unwrap_or(line);
    let token = line
        .split(|character: char| !character.is_ascii_alphanumeric() && character != '_')
        .find(|token| !token.is_empty());
    matches!(token, Some("mod" | "class"))
}

pub(super) fn runtime_smart_context_repo_map_module_from_path(
    path: Option<&str>,
) -> Result<Option<String>, RepoMapInputTooLong> {
    let Some(path) = path else {
        return Ok(None);
    };
    if path.len() > REPO_MAP_INPUT_LIMIT {
        return Err(RepoMapInputTooLong);
    }
    let path = path.strip_prefix("a/").unwrap_or(path);
    let path = path.strip_prefix("b/").unwrap_or(path);
    let path = path.strip_prefix("./").unwrap_or(path).trim_matches('"');
    let path = path.rsplit_once('.').map_or(path, |(stem, _)| stem);
    let mut parts = path
        .split(['/', '\\'])
        .filter(|part| !part.is_empty() && *part != ".")
        .peekable();
    let Some(mut head) = parts.next() else {
        return Ok(None);
    };
    if head == "src"
        && let Some(next) = parts.next()
    {
        head = next;
    }
    if head.len() > REPO_MODULE_BYTES_LIMIT {
        return Ok(None);
    }
    let mut module = head.to_owned();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() && matches!(part, "mod" | "lib" | "main" | "index") {
            break;
        }
        if module.len() + 2 + part.len() > REPO_MODULE_BYTES_LIMIT {
            return Ok(None);
        }
        module.push_str("::");
        module.push_str(part);
    }
    Ok(Some(module))
}

pub(super) fn runtime_smart_context_repo_map_symbol_kind(
    range: &RuntimeSmartContextArtifactSemanticLineRange,
) -> Result<RuntimeSmartContextArtifactRepoMapEntryKind, RepoMapInputTooLong> {
    let label = range.label.as_deref();
    if label.is_some_and(|label| label.len() > REPO_MAP_INPUT_LIMIT)
        || range.text.len() > REPO_MAP_INPUT_LIMIT
    {
        return Err(RepoMapInputTooLong);
    }
    Ok(match label {
        Some("test_symbol") => RuntimeSmartContextArtifactRepoMapEntryKind::Test,
        Some("symbol") if repo_symbol_is_module_like(&range.text) => {
            RuntimeSmartContextArtifactRepoMapEntryKind::Module
        }
        _ => RuntimeSmartContextArtifactRepoMapEntryKind::Symbol,
    })
}

pub(super) fn runtime_smart_context_repo_map_symbol_module(
    kind: RuntimeSmartContextArtifactRepoMapEntryKind,
    path: Option<&str>,
    symbol: &str,
) -> Result<Option<String>, RepoMapInputTooLong> {
    if kind == RuntimeSmartContextArtifactRepoMapEntryKind::Module {
        if path.is_some_and(|path| path.len() > REPO_MAP_INPUT_LIMIT) {
            return Err(RepoMapInputTooLong);
        }
        return Ok(runtime_smart_context_bounded_string(symbol));
    }
    runtime_smart_context_repo_map_module_from_path(path)
}

pub(super) fn runtime_smart_context_insert_repo_map_entry(
    entries: &mut BTreeMap<
        RuntimeSmartContextArtifactRepoMapKey,
        RuntimeSmartContextArtifactRepoMapEntry,
    >,
    entry: RuntimeSmartContextArtifactRepoMapEntry,
) {
    let key = (
        entry.kind,
        entry.path.clone(),
        entry.module.clone(),
        entry.symbol.clone(),
        entry.code.clone(),
    );
    match entries.entry(key) {
        Entry::Vacant(slot) => {
            slot.insert(entry);
        }
        Entry::Occupied(mut slot) => {
            let current = slot.get();
            if entry.order > current.order
                || (entry.order == current.order && entry.artifact_id < current.artifact_id)
            {
                slot.insert(entry);
            }
        }
    }
}

#[cfg(test)]
mod repo_map_name_tests {
    use super::*;

    #[test]
    fn module_names_preserve_legacy_prefix_quote_and_extension_rules() {
        for (path, expected) in [
            ("src/foo/mod.rs", Some("foo")),
            ("src/lib.rs", Some("lib")),
            ("a/src/api/client.ts", Some("api::client")),
            ("b/app/index.js", Some("app")),
            ("./pkg/main.py", Some("pkg")),
            ("src\\api\\mod.rs", Some("api")),
            ("\"a/src/foo.rs\"", Some("a::src::foo")),
            ("dir.name/file", Some("dir")),
            ("a/b/./src/雪.rs", Some("雪")),
            (".", None),
            ("", None),
        ] {
            assert_eq!(
                runtime_smart_context_repo_map_module_from_path(Some(path))
                    .unwrap()
                    .as_deref(),
                expected,
                "{path:?}"
            );
        }

        let module = "é".repeat(256);
        let path = format!("src/{module}/index.rs");
        assert_eq!(
            runtime_smart_context_repo_map_module_from_path(Some(&path))
                .unwrap()
                .as_deref(),
            Some(module.as_str()),
        );
        let too_long = format!("src/{module}x/index.rs");
        assert!(
            runtime_smart_context_repo_map_module_from_path(Some(&too_long))
                .unwrap()
                .is_none()
        );
    }
}

#[cfg(test)]
mod repo_path_tests {
    use super::*;

    fn path_range(
        start: usize,
        end: usize,
        path: Option<&str>,
    ) -> RuntimeSmartContextArtifactSemanticLineRange {
        RuntimeSmartContextArtifactSemanticLineRange {
            start,
            end,
            byte_len: 0,
            content_hash: String::new(),
            text: String::new(),
            label: None,
            path: path.map(str::to_owned),
            line: None,
            column: None,
            old_start: None,
            old_count: None,
            new_start: None,
            new_count: None,
            code: None,
            symbol: None,
        }
    }

    #[test]
    fn nearest_repo_path_considers_file_and_diff_ranges_and_start_ties() {
        let index = RuntimeSmartContextArtifactLineIndex {
            file_location_ranges: vec![
                path_range(5, 5, Some("src/first-雪.rs")),
                path_range(8, 9, Some("src/later.rs")),
                path_range(3, 20, None),
            ],
            diff_hunk_ranges: vec![
                path_range(3, 3, Some("src/earliest.rs")),
                path_range(5, 5, Some("src/tie.rs")),
            ],
            ..Default::default()
        };
        let mut complete = true;
        assert_eq!(
            runtime_smart_context_repo_map_nearest_path(&index, 4, &mut complete),
            Some("src/earliest.rs"),
            "equal distance prefers lower start even across range collections",
        );
        assert_eq!(
            runtime_smart_context_repo_map_nearest_path(&index, 8, &mut complete),
            Some("src/later.rs"),
        );
        assert_eq!(
            runtime_smart_context_repo_map_nearest_path(&index, 5, &mut complete),
            Some("src/first-雪.rs"),
            "equal start and distance must preserve the first input range",
        );
        assert!(complete);
    }

    #[test]
    fn nearest_repo_path_skips_missing_paths_but_preserves_empty_strings() {
        let mut index = RuntimeSmartContextArtifactLineIndex {
            file_location_ranges: vec![path_range(1, 10, None)],
            diff_hunk_ranges: vec![path_range(20, 22, None)],
            ..Default::default()
        };
        let mut complete = true;
        assert_eq!(
            runtime_smart_context_repo_map_nearest_path(&index, 4, &mut complete),
            None
        );
        index.diff_hunk_ranges.push(path_range(30, 33, Some("")));
        assert_eq!(
            runtime_smart_context_repo_map_nearest_path(&index, 4, &mut complete),
            Some(""),
        );
        index.file_location_ranges.clear();
        index.diff_hunk_ranges.clear();
        assert_eq!(
            runtime_smart_context_repo_map_nearest_path(&index, 4, &mut complete),
            None
        );
        assert!(complete);
    }

    #[test]
    fn nearest_repo_path_uses_healthy_rows_when_a_present_range_is_inverted() {
        let index = RuntimeSmartContextArtifactLineIndex {
            file_location_ranges: vec![
                path_range(usize::MAX, 0, None),
                path_range(5, 4, Some("src/inverted.rs")),
                path_range(2, 3, Some("src/healthy.rs")),
            ],
            ..Default::default()
        };
        let mut complete = true;
        assert_eq!(
            runtime_smart_context_repo_map_nearest_path(&index, 5, &mut complete),
            Some("src/healthy.rs"),
        );
        assert!(!complete);
    }

    #[test]
    fn repo_map_path_set_keeps_unique_sorted_originals_across_file_and_diff_ranges() {
        let index = RuntimeSmartContextArtifactLineIndex {
            file_location_ranges: vec![
                path_range(1, 1, Some("src/雪.rs")),
                path_range(1, 1, Some("src/a.rs")),
                path_range(1, 1, Some("\u{2003}")),
                path_range(1, 1, None),
                path_range(1, 1, Some(" src/a.rs ")),
            ],
            diff_hunk_ranges: vec![
                path_range(1, 1, Some("src/a.rs")),
                path_range(1, 1, Some("src/🦀.rs")),
                path_range(1, 1, Some("")),
                path_range(1, 1, Some("src/雪.rs")),
            ],
            ..Default::default()
        };
        assert_eq!(
            runtime_smart_context_repo_map_paths(&index).unwrap(),
            [" src/a.rs ", "src/a.rs", "src/雪.rs", "src/🦀.rs",]
        );
        assert_eq!(
            runtime_smart_context_repo_map_paths(&RuntimeSmartContextArtifactLineIndex::default())
                .unwrap(),
            Vec::<&str>::new(),
        );
    }

    #[test]
    fn repo_map_path_set_filters_only_whitespace_not_internal_or_surrounding_spaces() {
        let index = RuntimeSmartContextArtifactLineIndex {
            file_location_ranges: vec![
                path_range(1, 1, Some("\t")),
                path_range(1, 1, Some("  path with spaces  ")),
                path_range(1, 1, Some("\u{3000}")),
                path_range(1, 1, Some("x  y")),
                path_range(1, 1, Some("x  y")),
            ],
            ..Default::default()
        };
        assert_eq!(
            runtime_smart_context_repo_map_paths(&index).unwrap(),
            ["  path with spaces  ", "x  y"],
        );
    }
}

#[cfg(test)]
mod duplicate_chunk_tests {
    use super::*;

    fn fingerprint(
        hash: &str,
        byte_len: usize,
        start: usize,
        kind: &str,
    ) -> RuntimeSmartContextArtifactChunkFingerprint {
        RuntimeSmartContextArtifactChunkFingerprint {
            start,
            end: start,
            byte_len,
            content_hash: hash.to_owned(),
            kind: kind.to_owned(),
            label: None,
            path: None,
            code: None,
            symbol: None,
        }
    }

    #[test]
    fn duplicate_chunk_index_groups_hash_size_and_preserves_occurrences() {
        let chunks = [
            fingerprint("b", 1, 10, "window"),
            fingerprint("a", 2, 1, "error"),
            fingerprint("b", 1, 11, "file"),
            fingerprint("a", 2, 2, "diff"),
            fingerprint("a", 4, 3, "symbol"),
            fingerprint("a", 4, 4, "test"),
            fingerprint("solo", 1, 5, "window"),
        ];
        let (groups, complete) = runtime_smart_context_duplicate_chunk_fingerprints(&chunks);
        assert!(complete);
        assert_eq!(groups.len(), 3);
        assert_eq!(
            groups
                .iter()
                .map(|group| (
                    group.content_hash.as_str(),
                    group.byte_len,
                    group.occurrence_count
                ))
                .collect::<Vec<_>>(),
            [("a", 2, 2), ("a", 4, 2), ("b", 1, 2)],
        );
        assert_eq!(
            groups[0]
                .occurrences
                .iter()
                .map(|item| (item.start, item.kind.as_str()))
                .collect::<Vec<_>>(),
            [(1, "error"), (2, "diff")],
        );
        assert_eq!(
            groups[1]
                .occurrences
                .iter()
                .map(|item| item.start)
                .collect::<Vec<_>>(),
            [3, 4],
        );
        assert_eq!(
            groups[2]
                .occurrences
                .iter()
                .map(|item| item.start)
                .collect::<Vec<_>>(),
            [10, 11],
        );
    }

    #[test]
    fn duplicate_chunk_index_reports_truncated_metadata_without_data_loss() {
        let repeated = (0..9)
            .map(|index| fingerprint("duplicate", 1, index, "error"))
            .collect::<Vec<_>>();
        let (groups, complete) = runtime_smart_context_duplicate_chunk_fingerprints(&repeated);
        assert_eq!(groups.len(), 1);
        assert!(!complete);
        assert_eq!(groups[0].occurrence_count, 9);
        assert_eq!(groups[0].occurrences.len(), 8);

        let mut many = Vec::new();
        for index in 0..65 {
            for repeat in 0..2 {
                many.push(fingerprint(
                    &format!("hash-{index:04}"),
                    1,
                    index * 2 + repeat,
                    "test",
                ));
            }
        }
        let (groups, complete) = runtime_smart_context_duplicate_chunk_fingerprints(&many);
        assert_eq!(groups.len(), 64);
        assert!(!complete);
        assert_eq!(groups[0].content_hash, "hash-0000");
        assert_eq!(groups[63].content_hash, "hash-0063");
        assert_eq!(
            runtime_smart_context_duplicate_chunk_fingerprints(&[])
                .0
                .len(),
            0,
        );
        assert!(runtime_smart_context_duplicate_chunk_fingerprints(&[]).1);
    }
}
