//! Byte ranges for clipboard and persisted attachment paths in session text.

use super::CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES;
use std::ops::Range;

#[derive(Clone, Copy, Debug)]
pub(super) enum InlinePath {
    Clipboard,
    Attachment,
}

impl InlinePath {
    pub(super) fn next(self, contents: &str, cursor: usize) -> Option<(usize, usize)> {
        scan_inline_path(contents, cursor, self).expect("bounded session attachment scan failed")
    }

    pub(super) fn ranges(self, contents: &str) -> impl Iterator<Item = Range<usize>> + '_ {
        let mut cursor = 0;
        std::iter::from_fn(move || {
            let (start, end) = self.next(contents, cursor)?;
            cursor = end;
            Some(start..end)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PathScanError {
    InvalidInput,
    InvalidRange,
}

fn scan_inline_path(
    contents: &str,
    cursor: usize,
    kind: InlinePath,
) -> Result<Option<(usize, usize)>, PathScanError> {
    const CLIPBOARD: &[u8] = b"codex-clipboard-";
    const ATTACHMENT: &[u8] = b"/attachments/";

    let bytes = contents.as_bytes();
    if bytes.len() as u64 > CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES || cursor > bytes.len() {
        return Err(PathScanError::InvalidInput);
    }
    let cursor = next_scan_cursor(bytes, cursor);
    let tail = &bytes[cursor..];
    let (offset, marker_len) = match kind {
        InlinePath::Clipboard => (
            tail.windows(CLIPBOARD.len())
                .position(|window| window == CLIPBOARD),
            CLIPBOARD.len(),
        ),
        InlinePath::Attachment => (
            tail.windows(ATTACHMENT.len()).position(|window| {
                matches!(window[0], b'/' | b'\\')
                    && matches!(window[ATTACHMENT.len() - 1], b'/' | b'\\')
                    && &window[1..ATTACHMENT.len() - 1] == b"attachments"
            }),
            ATTACHMENT.len(),
        ),
    };
    let Some(offset) = offset else {
        return Ok(None);
    };

    let marker_start = cursor + offset;
    let mut start = marker_start;
    while start > cursor && path_byte(bytes[start - 1]) {
        start -= 1;
    }
    let marker_end = marker_start + marker_len;
    let mut end = marker_end;
    while end < bytes.len() && path_continues(bytes, end) {
        end += 1;
    }
    while end > marker_start && bytes[end - 1] == b'.' {
        end -= 1;
    }
    if start == marker_start || end <= marker_end {
        return Ok(None);
    }
    if contents.get(start..end).is_none() {
        return Err(PathScanError::InvalidRange);
    }
    Ok(Some((start, end)))
}

fn next_scan_cursor(bytes: &[u8], cursor: usize) -> usize {
    if bytes.get(cursor) != Some(&b'\\') {
        return cursor;
    }
    match bytes.get(cursor + 1) {
        Some(b'u')
            if bytes
                .get(cursor + 2..cursor + 6)
                .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit)) =>
        {
            cursor + 6
        }
        Some(b'"' | b'b' | b'f' | b'n' | b'r' | b't') => cursor + 2,
        _ => cursor,
    }
}

fn path_continues(bytes: &[u8], index: usize) -> bool {
    if bytes[index] == b'\\' {
        if index > 0 && bytes[index - 1] == b'\\' {
            return true;
        }
        let mut end = index;
        while bytes.get(end) == Some(&b'\\') {
            end += 1;
        }
        if !(end - index).is_multiple_of(2)
            && matches!(
                bytes.get(end),
                Some(b'"' | b'b' | b'f' | b'n' | b'r' | b't' | b'u')
            )
        {
            return false;
        }
    }
    path_byte(bytes[index])
}

fn path_byte(byte: u8) -> bool {
    !matches!(
        byte,
        b'"' | b'\''
            | b'<'
            | b'>'
            | b'('
            | b')'
            | b'['
            | b']'
            | b'{'
            | b'}'
            | b','
            | b';'
            | b' '
            | b'\t'
            | b'\r'
            | b'\n'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachment_scan_resumes_after_an_escaped_newline() {
        let contents = r"/tmp/attachments/first/image-1.png\n/tmp/attachments/second/image-2.png";
        let first = InlinePath::Attachment.next(contents, 0).unwrap();
        let second = InlinePath::Attachment.next(contents, first.1).unwrap();
        assert_eq!(
            &contents[first.0..first.1],
            "/tmp/attachments/first/image-1.png"
        );
        assert_eq!(
            &contents[second.0..second.1],
            "/tmp/attachments/second/image-2.png"
        );
    }

    #[test]
    fn clipboard_scan_checks_the_first_marker_and_utf8_boundaries() {
        let contents = "codex-clipboard-first.png /tmp/codex-clipboard-second.png";
        assert_eq!(InlinePath::Clipboard.next(contents, 0), None);
        assert_eq!(
            scan_inline_path(
                "é/tmp/codex-clipboard-fixture.png",
                1,
                InlinePath::Clipboard
            ),
            Err(PathScanError::InvalidRange)
        );
    }

    #[test]
    fn scanner_cursor_stays_on_utf8_boundaries_after_a_malformed_escape() {
        let contents = r"\u1😀é";
        let cursor = next_scan_cursor(contents.as_bytes(), 0);
        assert!(contents.is_char_boundary(cursor));
        assert_eq!(next_scan_cursor(br"\u0020", 0), 6);
    }
}
