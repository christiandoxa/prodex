use crate::runtime_state_shared::{
    RUNTIME_SMART_CONTEXT_MAX_LINE_INDEX_EXCERPT_BYTES as MAX_EXCERPT_BYTES,
    RUNTIME_SMART_CONTEXT_MAX_SEMANTIC_FIELD_BYTES as MAX_FIELD_BYTES,
    RUNTIME_SMART_CONTEXT_MAX_SEMANTIC_LINE_INDEX_RANGES as MAX_RANGES,
};
use std::borrow::Cow;

const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;
const MAX_PREFIX_LINES: usize = 6;
const MAX_RANGE_LINES: usize = 24;
const MAX_SIGNATURE_LINES: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SymbolLabel {
    Function,
    Test,
    Symbol,
}

impl SymbolLabel {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::Test => "test_symbol",
            Self::Symbol => "symbol",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SymbolRangePlan {
    pub(super) start_line: usize,
    pub(super) end_line: usize,
    pub(super) declaration_line: usize,
    pub(super) label: SymbolLabel,
    pub(super) symbol: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct SymbolIndexPlan {
    pub(super) complete: bool,
    pub(super) ranges: Vec<SymbolRangePlan>,
}

pub(super) fn index(
    text_bytes: usize,
    lines: &[&str],
    max_ranges: usize,
    max_excerpt_bytes: usize,
) -> SymbolIndexPlan {
    if text_bytes > MAX_INPUT_BYTES
        || max_ranges > MAX_RANGES
        || max_excerpt_bytes > MAX_EXCERPT_BYTES
    {
        return SymbolIndexPlan::default();
    }
    let mut plan = SymbolIndexPlan {
        complete: true,
        ..Default::default()
    };
    for (index, line) in lines.iter().enumerate() {
        let Some(declaration) = parse_declaration(line.trim_start(), lines, index) else {
            continue;
        };
        if plan.ranges.len() >= max_ranges {
            plan.complete = false;
            continue;
        }
        let start = prefix_start(lines, index);
        let end = match declaration.style {
            Style::Brace => brace_end(lines, index),
            Style::Python => python_end(lines, index),
        };
        let bytes = lines[start..=end]
            .iter()
            .map(|line| line.len())
            .sum::<usize>()
            + end
            - start;
        if bytes > max_excerpt_bytes {
            plan.complete = false;
            continue;
        }
        let symbol = if declaration.impl_name {
            Cow::Owned(format!("impl {}", declaration.name))
        } else {
            Cow::Borrowed(declaration.name)
        };
        // Multiple declarations can cover the same source lines and symbol name.
        if plan.ranges.iter().any(|range| {
            range.start_line == start + 1
                && range.end_line == end + 1
                && range.label == declaration.label
                && range.symbol == symbol
        }) {
            continue;
        }
        plan.ranges.push(SymbolRangePlan {
            start_line: start + 1,
            end_line: end + 1,
            declaration_line: index + 1,
            label: declaration.label,
            symbol: symbol.into_owned(),
        });
    }
    plan
}

enum Style {
    Brace,
    Python,
}

struct Declaration<'a> {
    name: &'a str,
    label: SymbolLabel,
    style: Style,
    impl_name: bool,
}

fn parse_declaration<'a>(line: &'a str, lines: &[&str], index: usize) -> Option<Declaration<'a>> {
    if line.is_empty()
        || line.starts_with("//")
        || line.starts_with("/*")
        || line.starts_with("#[")
        || line.starts_with(['*', '@'])
    {
        return None;
    }
    if let Some(name) = after_keyword(line, "fn ") {
        return Some(Declaration {
            name,
            label: if has_rust_test_attribute(lines, index) {
                SymbolLabel::Test
            } else {
                SymbolLabel::Function
            },
            style: Style::Brace,
            impl_name: false,
        });
    }
    if let Some(name) = line
        .strip_prefix("async def ")
        .or_else(|| line.strip_prefix("def "))
        .and_then(identifier)
    {
        return Some(Declaration {
            name,
            label: if name.starts_with("test_") {
                SymbolLabel::Test
            } else {
                SymbolLabel::Function
            },
            style: Style::Python,
            impl_name: false,
        });
    }
    if let Some(name) = test_name(line) {
        return Some(Declaration {
            name,
            label: SymbolLabel::Test,
            style: Style::Brace,
            impl_name: false,
        });
    }
    if let Some(name) = js_function_name(line) {
        return Some(Declaration {
            name,
            label: SymbolLabel::Function,
            style: Style::Brace,
            impl_name: false,
        });
    }
    for keyword in ["struct ", "enum ", "trait ", "impl ", "mod ", "class "] {
        if let Some(name) = after_keyword(line, keyword) {
            return Some(Declaration {
                name,
                label: SymbolLabel::Symbol,
                style: Style::Brace,
                impl_name: keyword == "impl ",
            });
        }
    }
    None
}

fn after_keyword<'a>(line: &'a str, keyword: &str) -> Option<&'a str> {
    let (_, suffix) = line.split_once(keyword)?;
    identifier(suffix.trim_start_matches('*'))
}

fn identifier(value: &str) -> Option<&str> {
    let value = value.trim_start();
    let len = value
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | b'#'))
        .count();
    let name = &value[..len];
    bounded_field(name.strip_prefix("r#").unwrap_or(name))
}

fn bounded_field(name: &str) -> Option<&str> {
    (!name.is_empty() && name.len() <= MAX_FIELD_BYTES).then_some(name)
}

fn test_name(line: &str) -> Option<&str> {
    let (suffix, fallback) = if let Some(suffix) = line.strip_prefix("test(") {
        (suffix, "test")
    } else {
        (line.strip_prefix("it(")?, "it")
    };
    let suffix = suffix.trim_start();
    for quote in ['"', '\''] {
        if let Some((name, _)) = suffix
            .strip_prefix(quote)
            .and_then(|rest| rest.split_once(quote))
        {
            return bounded_field(name);
        }
    }
    Some(fallback)
}

fn js_function_name(line: &str) -> Option<&str> {
    if let Some(name) = after_keyword(line, "function ") {
        return Some(name);
    }
    let (left, right) = line.split_once('=')?;
    if !right.contains("=>") && !right.trim_start().starts_with("function") {
        return None;
    }
    identifier(
        left.split_whitespace()
            .next_back()?
            .trim_matches([':', '?']),
    )
}

fn has_rust_test_attribute(lines: &[&str], declaration: usize) -> bool {
    let lower = declaration.saturating_sub(MAX_PREFIX_LINES);
    for line in lines[lower..declaration]
        .iter()
        .rev()
        .map(|line| line.trim())
    {
        if line.is_empty() {
            continue;
        }
        if line == "#[test]"
            || ["#[tokio::test", "#[async_std::test", "#[rstest"]
                .iter()
                .any(|prefix| line.starts_with(prefix))
        {
            return true;
        }
        if !line.starts_with("#[") {
            break;
        }
    }
    false
}

fn prefix_start(lines: &[&str], declaration: usize) -> usize {
    let lower = declaration.saturating_sub(MAX_PREFIX_LINES);
    let mut start = declaration;
    while start > lower {
        let previous = lines[start - 1].trim_start();
        if !(previous.is_empty()
            || previous.starts_with("#[")
            || previous.starts_with('@')
            || previous.starts_with("//"))
        {
            break;
        }
        start -= 1;
    }
    start
}

fn brace_end(lines: &[&str], declaration: usize) -> usize {
    let last = (declaration + MAX_RANGE_LINES - 1).min(lines.len() - 1);
    let mut balance = 0i64;
    let mut opened = false;
    for (offset, line) in lines[declaration..=last].iter().enumerate() {
        for byte in line.bytes() {
            if byte == b'{' {
                opened = true;
                balance += 1;
            } else if byte == b'}' && opened {
                balance -= 1;
            }
        }
        if (opened && balance <= 0)
            || (!opened
                && offset > 0
                && (offset >= MAX_SIGNATURE_LINES || line.trim_end().ends_with(';')))
        {
            return declaration + offset;
        }
    }
    last
}

fn python_end(lines: &[&str], declaration: usize) -> usize {
    let base_indent = lines[declaration]
        .chars()
        .take_while(|ch| ch.is_whitespace())
        .count();
    let last = (declaration + MAX_RANGE_LINES - 1).min(lines.len() - 1);
    for (offset, line) in lines[declaration + 1..last + 1].iter().enumerate() {
        let trimmed = line.trim_start();
        if !trimmed.is_empty()
            && !trimmed.starts_with('#')
            && line.chars().take_while(|ch| ch.is_whitespace()).count() <= base_indent
        {
            return declaration + offset;
        }
    }
    last
}

#[cfg(test)]
#[path = "symbols_tests.rs"]
mod tests;
