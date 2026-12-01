//! Image path attributes in session text, with separate observation and rewrite cursors.

use super::CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES;
use std::ops::Range;

#[derive(Clone, Copy, Debug)]
pub(super) enum ImageTagScan {
    WholeTags,
    RewritePaths,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ImageTagScanError {
    InvalidInput,
    Capacity,
}

pub(super) fn image_tag_path_ranges(
    contents: &str,
    mode: ImageTagScan,
) -> Result<Vec<Range<usize>>, ImageTagScanError> {
    if contents.len() as u64 > CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES {
        return Err(ImageTagScanError::InvalidInput);
    }
    let mut rows = Vec::new();
    let mut cursor = 0;
    while let Some(start) = contents[cursor..].find("<image ") {
        let start = cursor + start;
        let tag = &contents[start..];
        let Some(end) = tag.find('>') else {
            break;
        };

        cursor = start + end;
        if let Some(range) = image_path(&tag[..end]) {
            let range = start + range.start..start + range.end;
            if matches!(mode, ImageTagScan::RewritePaths) {
                cursor = range.end;
            }
            rows.try_reserve(1)
                .map_err(|_| ImageTagScanError::Capacity)?;
            rows.push(range);
        }
    }
    Ok(rows)
}

fn image_path(tag: &str) -> Option<Range<usize>> {
    const ESCAPED: &str = "path=\\\"";
    const PLAIN: &str = "path=\"";

    // An escaped attribute takes precedence even after an earlier plain attribute.
    let (start, delimiter) = if let Some(index) = tag.find(ESCAPED) {
        (index + ESCAPED.len(), "\\\"")
    } else {
        (tag.find(PLAIN)? + PLAIN.len(), "\"")
    };
    let end = start + tag[start..].find(delimiter)?;
    Some(start..end)
}

#[cfg(test)]
#[path = "../../tests/src/image_attachments/image_tags.rs"]
mod tests;
