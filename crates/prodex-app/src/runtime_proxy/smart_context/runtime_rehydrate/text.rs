use super::super::{RuntimeSmartContextArtifactReference, RuntimeSmartContextLineRange};
use std::borrow::Cow;

const MAX_TEXT_BYTES: usize = 64 * 1024 * 1024;
const MAX_RANGES: usize = 1_048_576;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ArtifactTextError {
    InvalidInput,
    Capacity,
}

pub(super) struct ArtifactLines<'text, 'reference> {
    original: &'text str,
    lines: Vec<&'text str>,
    ranges: &'reference [RuntimeSmartContextLineRange],
}

pub(super) fn artifact_lines<'text, 'reference>(
    text: &'text str,
    reference: &'reference RuntimeSmartContextArtifactReference,
) -> Result<Option<ArtifactLines<'text, 'reference>>, ArtifactTextError> {
    let ranges = if reference.line_ranges.is_empty() {
        reference.line_range.as_slice()
    } else {
        reference.line_ranges.as_slice()
    };
    if text.len() > MAX_TEXT_BYTES
        || ranges.len() > MAX_RANGES
        || ranges
            .iter()
            .any(|range| range.start == 0 || range.end < range.start)
    {
        return Err(ArtifactTextError::InvalidInput);
    }

    let mut lines = Vec::new();
    if !ranges.is_empty() {
        let line_capacity = text.bytes().filter(|&byte| byte == b'\n').count() + 1;
        lines
            .try_reserve_exact(line_capacity)
            .map_err(|_| ArtifactTextError::Capacity)?;
        lines.extend(text.lines());
        if ranges.iter().any(|range| range.start > lines.len()) {
            return Ok(None);
        }
    }
    Ok(Some(ArtifactLines {
        original: text,
        lines,
        ranges,
    }))
}

impl<'text> ArtifactLines<'text, '_> {
    pub(super) fn byte_len(&self) -> Result<usize, ArtifactTextError> {
        if self.ranges.is_empty() {
            return Ok(self.original.len());
        }
        self.selected_lines()
            .try_fold(0_usize, |bytes, line| bytes.checked_add(line.len() + 1))
            .map(|bytes| bytes.saturating_sub(1))
            .ok_or(ArtifactTextError::Capacity)
    }

    pub(super) fn render(self) -> Result<Cow<'text, str>, ArtifactTextError> {
        if self.ranges.is_empty() {
            return Ok(Cow::Borrowed(self.original));
        }
        let mut text = String::new();
        text.try_reserve_exact(self.byte_len()?)
            .map_err(|_| ArtifactTextError::Capacity)?;
        for (index, line) in self.selected_lines().enumerate() {
            if index > 0 {
                text.push('\n');
            }
            text.push_str(line);
        }
        Ok(Cow::Owned(text))
    }

    fn selected_lines(&self) -> impl Iterator<Item = &'text str> {
        self.ranges.iter().flat_map(|range| {
            self.lines[range.start - 1..range.end.min(self.lines.len())]
                .iter()
                .copied()
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ArtifactReplacement {
    Continue(String),
    Complete(String),
}

pub(super) fn replace_artifact_reference(
    text: &str,
    reference: &RuntimeSmartContextArtifactReference,
    replacement: Cow<'_, str>,
) -> Result<Option<ArtifactReplacement>, ArtifactTextError> {
    let id = &reference.id;
    let marker = &reference.marker;
    if [text.len(), id.len(), marker.len(), replacement.len()]
        .into_iter()
        .any(|bytes| bytes > MAX_TEXT_BYTES)
    {
        return Err(ArtifactTextError::InvalidInput);
    }

    let legacy = artifact_marker("prodex-artifact:", id)?;
    let short_prefix = if id.starts_with("sc2:") || id.starts_with("sc:") {
        "p"
    } else {
        "psc:"
    };
    let short = artifact_marker(short_prefix, id)?;
    let trimmed = text.trim();
    if reference.line_range.is_none() {
        let first = trimmed.split_once('\n').map_or(trimmed, |(line, _)| line);
        let verbose = ["prodex-sc artifact ", "prodex-sc repeat "]
            .iter()
            .any(|&prefix| first.starts_with(prefix));
        let compact = [
            "psc art ",
            "psc rep ",
            "psc repeat ",
            "psc co ",
            "psc cmdout ",
        ]
        .iter()
        .any(|&prefix| first.starts_with(prefix));
        if (verbose && first.contains(&legacy)) || ((verbose || compact) && first.contains(&short))
        {
            return Ok(Some(ArtifactReplacement::Complete(
                replacement.into_owned(),
            )));
        }
    }

    for pattern in [marker.as_str(), &legacy, &short] {
        let mut matches = text.match_indices(pattern).peekable();
        if matches.peek().is_none() {
            continue;
        }
        if text.len() == pattern.len() {
            return Ok(Some(ArtifactReplacement::Continue(
                replacement.into_owned(),
            )));
        }

        let count = matches.clone().count();
        let bytes = replacement
            .len()
            .checked_mul(count)
            .and_then(|bytes| bytes.checked_add(text.len() - pattern.len() * count))
            .ok_or(ArtifactTextError::Capacity)?;
        let mut output = String::new();
        output
            .try_reserve_exact(bytes)
            .map_err(|_| ArtifactTextError::Capacity)?;
        let mut cursor = 0;
        for (index, matched) in matches {
            output.push_str(&text[cursor..index]);
            output.push_str(&replacement);
            cursor = index + matched.len();
        }
        output.push_str(&text[cursor..]);
        return Ok(Some(ArtifactReplacement::Continue(output)));
    }
    Ok((trimmed == id.as_str()).then(|| ArtifactReplacement::Continue(replacement.into_owned())))
}

fn artifact_marker(prefix: &str, id: &str) -> Result<String, ArtifactTextError> {
    let mut marker = String::new();
    marker
        .try_reserve_exact(prefix.len() + id.len())
        .map_err(|_| ArtifactTextError::Capacity)?;
    marker.push_str(prefix);
    marker.push_str(id);
    Ok(marker)
}
