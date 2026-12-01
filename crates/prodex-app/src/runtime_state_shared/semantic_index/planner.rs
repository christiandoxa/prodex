use crate::runtime_state_shared::{
    RUNTIME_SMART_CONTEXT_MAX_LINE_INDEX_EXCERPT_BYTES as MAX_EXCERPT_BYTES,
    RUNTIME_SMART_CONTEXT_MAX_SEMANTIC_FIELD_BYTES as MAX_FIELD_BYTES,
    RUNTIME_SMART_CONTEXT_MAX_SEMANTIC_LINE_INDEX_RANGES as MAX_RANGES,
};
use std::borrow::Cow;

#[path = "markers.rs"]
mod markers;

const MAX_INPUT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum CommandLineKind {
    Diff,
    CargoBuild,
    NpmTest,
    CargoTest,
    Python,
}

impl CommandLineKind {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Diff => "diff",
            Self::CargoBuild => "cargo-build",
            Self::NpmTest => "npm-test",
            Self::CargoTest => "cargo-test",
            Self::Python => "python",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SemanticRangeKind {
    FileLocation,
    DiffHunk,
    TestFailure,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SemanticRangePlan<'a> {
    pub(super) kind: SemanticRangeKind,
    pub(super) start_line: usize,
    pub(super) end_line: usize,
    pub(super) path: Option<&'a str>,
    pub(super) line: Option<usize>,
    pub(super) column: Option<usize>,
    pub(super) old_start: Option<usize>,
    pub(super) old_count: Option<usize>,
    pub(super) new_start: Option<usize>,
    pub(super) new_count: Option<usize>,
    pub(super) code: Option<Cow<'a, str>>,
    pub(super) symbol: Option<&'a str>,
}

impl SemanticRangePlan<'_> {
    fn new(kind: SemanticRangeKind, start_line: usize, end_line: usize) -> Self {
        Self {
            kind,
            start_line,
            end_line,
            path: None,
            line: None,
            column: None,
            old_start: None,
            old_count: Some(0),
            new_start: None,
            new_count: Some(0),
            code: None,
            symbol: None,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct SemanticIndexPlan<'a> {
    pub(super) complete: bool,
    pub(super) command_kind: Option<CommandLineKind>,
    pub(super) ranges: Vec<SemanticRangePlan<'a>>,
}

struct Planner<'a> {
    output: SemanticIndexPlan<'a>,
    max_ranges: usize,
    max_excerpt_bytes: usize,
    remaining_field_bytes: usize,
}

impl<'a> Planner<'a> {
    fn reserve_field(&mut self, size: usize) -> bool {
        let Some(remaining) = self.remaining_field_bytes.checked_sub(size) else {
            self.output.complete = false;
            return false;
        };
        self.remaining_field_bytes = remaining;
        true
    }

    fn emit(&mut self, range: SemanticRangePlan<'a>, lines: &[&str]) {
        let excerpt_bytes = range
            .start_line
            .checked_sub(1)
            .and_then(|start| lines.get(start..range.end_line))
            .filter(|excerpt| !excerpt.is_empty())
            .map(|excerpt| {
                excerpt.iter().map(|line| line.len()).sum::<usize>() + excerpt.len() - 1
            });
        if self.output.ranges.len() >= self.max_ranges
            || excerpt_bytes.is_none_or(|bytes| bytes > self.max_excerpt_bytes)
        {
            self.output.complete = false;
            return;
        }
        // Numeric file and diff positions do not distinguish records that span the same lines.
        if self.output.ranges.iter().any(|record| {
            record.kind == range.kind
                && record.start_line == range.start_line
                && record.end_line == range.end_line
                && record.path == range.path
                && record.code == range.code
                && record.symbol == range.symbol
        }) {
            return;
        }
        self.output.ranges.push(range);
    }
}

pub(super) fn semantic_index<'a>(
    text: &str,
    lines: &[&'a str],
    max_ranges: usize,
    max_excerpt_bytes: usize,
) -> SemanticIndexPlan<'a> {
    if text.len() > MAX_INPUT_BYTES
        || max_ranges > MAX_RANGES
        || max_excerpt_bytes > MAX_EXCERPT_BYTES
    {
        return SemanticIndexPlan::default();
    }
    // Fields consume this budget before range validation, including fields of discarded ranges.
    let mut planner = Planner {
        output: SemanticIndexPlan {
            complete: true,
            ..Default::default()
        },
        max_ranges,
        max_excerpt_bytes,
        remaining_field_bytes: max_ranges * MAX_FIELD_BYTES * 3 + 1,
    };
    let mut current_diff_path = None;

    for (index, line) in lines.iter().enumerate() {
        let line_number = index + 1;
        let command = markers::command_line_kind(line);
        planner.output.command_kind = planner.output.command_kind.max(command);
        if let Some(path) = markers::diff_path(line) {
            current_diff_path = planner.reserve_field(path.len()).then_some(path);
        }
        if let Some((old, new)) = markers::diff_hunk(line) {
            let end = markers::diff_hunk_end(lines, index);
            let mut range = SemanticRangePlan::new(SemanticRangeKind::DiffHunk, line_number, end);
            range.path = current_diff_path;
            range.old_start = Some(old.start);
            range.old_count = Some(old.count);
            range.new_start = Some(new.start);
            range.new_count = Some(new.count);
            planner.emit(range, lines);
        }
        if let Some(location) = markers::file_location(line)
            && planner.reserve_field(location.path.len())
        {
            let mut range =
                SemanticRangePlan::new(SemanticRangeKind::FileLocation, line_number, line_number);
            range.path = Some(location.path);
            range.line = Some(location.line);
            range.column = location.column;
            planner.emit(range, lines);
        }
        if markers::test_failure(line) {
            let mut range = SemanticRangePlan::new(
                SemanticRangeKind::TestFailure,
                index.max(1),
                (line_number + 1).min(lines.len()),
            );
            range.symbol =
                markers::test_symbol(line).filter(|symbol| planner.reserve_field(symbol.len()));
            planner.emit(range, lines);
        }
        if let Some(code) = markers::error_code(line)
            && planner.reserve_field(code.len())
        {
            let mut range =
                SemanticRangePlan::new(SemanticRangeKind::Error, line_number, line_number);
            range.code = Some(code);
            planner.emit(range, lines);
        }
    }
    planner.output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_index_preserves_quoted_diff_paths_and_unicode_error_markers() {
        let text = concat!(
            "Traceback (most recent call last):\n",
            " --> (file://a/src/雪.rs:22:5)\n",
            "+++ \"a/src/雪.rs\"\n",
            "@@ -20,2 +20,3 @@\n",
            "-old\n",
            "+new\n",
            "process exit code \u{2003}17\n",
            "server status code \u{00a0}503",
        );
        let lines = text.lines().collect::<Vec<_>>();
        let plan = semantic_index(text, &lines, 32, 16 * 1024);
        assert!(plan.complete);
        assert_eq!(plan.command_kind, Some(CommandLineKind::Python));
        assert!(plan.ranges.iter().any(|range| {
            range.kind == SemanticRangeKind::FileLocation
                && range.path == Some("src/雪.rs")
                && range.line == Some(22)
                && range.column == Some(5)
        }));
        assert!(plan.ranges.iter().any(|range| {
            range.kind == SemanticRangeKind::DiffHunk
                && range.path == Some("a/src/雪.rs")
                && range.old_count == Some(2)
                && range.new_count == Some(3)
        }));
        for expected in ["exit_code_17", "status_code_503"] {
            assert!(plan.ranges.iter().any(|range| {
                range.kind == SemanticRangeKind::Error && range.code.as_deref() == Some(expected)
            }));
        }
    }

    #[test]
    fn semantic_index_batch_plans_ranges_and_command_precedence() {
        let text = "running 1 test\n---- tests::fails stdout ----\nerror[E0277]: failed\n --> src/main.rs:22:5\n--- a/src/main.rs\n+++ b/src/main.rs\n@@ -20,2 +20,3 @@ fn demo()\n-old\n+new\ntest result: FAILED";
        let lines = text.lines().collect::<Vec<_>>();
        let plan = semantic_index(text, &lines, 32, 16 * 1024);
        assert!(plan.complete);
        assert_eq!(plan.command_kind, Some(CommandLineKind::CargoTest));
        assert!(plan.ranges.iter().any(|range| {
            range.kind == SemanticRangeKind::FileLocation
                && range.path == Some("src/main.rs")
                && range.line == Some(22)
                && range.column == Some(5)
        }));
        assert!(plan.ranges.iter().any(|range| {
            range.kind == SemanticRangeKind::DiffHunk
                && range.path == Some("src/main.rs")
                && range.old_start == Some(20)
                && range.new_count == Some(3)
        }));
        assert!(plan.ranges.iter().any(|range| {
            range.kind == SemanticRangeKind::TestFailure && range.symbol == Some("tests::fails")
        }));
        assert!(plan.ranges.iter().any(|range| {
            range.kind == SemanticRangeKind::Error && range.code.as_deref() == Some("E0277")
        }));
    }

    #[test]
    fn semantic_index_batch_reports_bounded_capacity() {
        let text = (0..4)
            .map(|index| format!("src/file{index}.rs:1:1"))
            .collect::<Vec<_>>()
            .join("\n");
        let lines = text.lines().collect::<Vec<_>>();
        let plan = semantic_index(text.as_str(), &lines, 2, 16 * 1024);
        assert_eq!(plan.ranges.len(), 2);
        assert!(!plan.complete);

        let duplicate_text = "test result: FAILED\ntest result: FAILED";
        let duplicate_lines = duplicate_text.lines().collect::<Vec<_>>();
        let duplicate = semantic_index(duplicate_text, &duplicate_lines, 8, 16 * 1024);
        assert_eq!(duplicate.ranges.len(), 1);
        assert!(duplicate.complete);
    }
}
