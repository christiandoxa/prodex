use super::{
    RUNTIME_SMART_CONTEXT_MAX_LINE_INDEX_EXCERPT_BYTES,
    RUNTIME_SMART_CONTEXT_MAX_SEMANTIC_LINE_INDEX_RANGES,
    RuntimeSmartContextArtifactSemanticLineRange,
};
use planner::SemanticRangeKind;

#[path = "semantic_index/planner.rs"]
mod planner;
#[path = "semantic_index/ranges.rs"]
mod ranges;
#[path = "semantic_index/util.rs"]
mod util;

pub(super) use ranges::runtime_smart_context_line_excerpt;
pub(super) use util::*;

#[derive(Default)]
pub(super) struct RuntimeSmartContextArtifactSemanticLineIndexParts {
    pub(super) file_location_ranges: Vec<RuntimeSmartContextArtifactSemanticLineRange>,
    pub(super) diff_hunk_ranges: Vec<RuntimeSmartContextArtifactSemanticLineRange>,
    pub(super) test_failure_ranges: Vec<RuntimeSmartContextArtifactSemanticLineRange>,
    pub(super) error_ranges: Vec<RuntimeSmartContextArtifactSemanticLineRange>,
    pub(super) symbol_ranges: Vec<RuntimeSmartContextArtifactSemanticLineRange>,
    pub(super) command_kind: Option<String>,
    pub(super) complete: bool,
    pub(super) symbol_complete: bool,
}

pub(super) fn runtime_smart_context_artifact_semantic_line_index(
    text: &str,
    lines: &[&str],
) -> RuntimeSmartContextArtifactSemanticLineIndexParts {
    let semantic = planner::semantic_index(
        text,
        lines,
        RUNTIME_SMART_CONTEXT_MAX_SEMANTIC_LINE_INDEX_RANGES,
        RUNTIME_SMART_CONTEXT_MAX_LINE_INDEX_EXCERPT_BYTES,
    );
    let remaining =
        RUNTIME_SMART_CONTEXT_MAX_SEMANTIC_LINE_INDEX_RANGES.saturating_sub(semantic.ranges.len());
    let mut parts = RuntimeSmartContextArtifactSemanticLineIndexParts {
        complete: semantic.complete,
        symbol_complete: true,
        command_kind: semantic.command_kind.map(|kind| kind.as_str().to_owned()),
        ..Default::default()
    };

    for plan in semantic.ranges {
        let kind = plan.kind;
        let Some(range) = ranges::runtime_smart_context_materialize_semantic_range(lines, plan)
        else {
            parts.complete = false;
            continue;
        };
        match kind {
            SemanticRangeKind::FileLocation => parts.file_location_ranges.push(range),
            SemanticRangeKind::DiffHunk => parts.diff_hunk_ranges.push(range),
            SemanticRangeKind::TestFailure => parts.test_failure_ranges.push(range),
            SemanticRangeKind::Error => parts.error_ranges.push(range),
        }
    }

    let symbols = prodex_mojo_core::smart_context_symbols::index(
        text,
        remaining,
        RUNTIME_SMART_CONTEXT_MAX_LINE_INDEX_EXCERPT_BYTES,
    )
    .expect("Mojo Smart Context symbol index returned invalid output");
    parts.symbol_complete = symbols.complete;
    for symbol in symbols.ranges {
        let text = lines[symbol.start_line - 1..symbol.end_line].join("\n");
        parts
            .symbol_ranges
            .push(RuntimeSmartContextArtifactSemanticLineRange {
                start: symbol.start_line,
                end: symbol.end_line,
                byte_len: text.len(),
                content_hash: runtime_proxy_crate::smart_context_hash_text(&text),
                text,
                label: Some(
                    match symbol.label {
                        prodex_mojo_core::smart_context_symbols::SymbolLabel::Function => {
                            "function"
                        }
                        prodex_mojo_core::smart_context_symbols::SymbolLabel::Test => "test_symbol",
                        prodex_mojo_core::smart_context_symbols::SymbolLabel::Symbol => "symbol",
                    }
                    .to_string(),
                ),
                line: Some(symbol.declaration_line),
                symbol: Some(symbol.symbol),
                path: None,
                column: None,
                old_start: None,
                old_count: None,
                new_start: None,
                new_count: None,
                code: None,
            });
    }

    parts
}
