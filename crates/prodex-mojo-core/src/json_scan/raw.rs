//! Iterate the original ranges of a structurally scanned JSON fragment.

use std::ops::Range;

use super::{scan_string, scan_value, skip_whitespace};
use crate::MojoError;

type Result<T> = std::result::Result<T, MojoError>;
type MemberSpans = (Range<usize>, Range<usize>);

#[cfg(feature = "mojo-runtime")]
pub(crate) fn trim_start(raw: &str) -> &str {
    &raw[raw.len() - skip_whitespace(raw.as_bytes()).len()..]
}

fn value_span(raw: &[u8], closing_index: usize, depth: usize) -> Result<(Range<usize>, &[u8])> {
    let raw = skip_whitespace(raw);
    let tail = scan_value(raw, depth).ok_or(MojoError::InvalidInput)?;
    let span = closing_index - raw.len()..closing_index - tail.len();
    let rest = skip_whitespace(tail);
    if rest.is_empty() {
        return Ok((span, rest));
    }
    let rest = rest.strip_prefix(b",").ok_or(MojoError::InvalidInput)?;
    Ok((span, skip_whitespace(rest)))
}

pub(crate) fn object_spans(
    raw: &[u8],
    depth: usize,
) -> Result<impl Iterator<Item = Result<MemberSpans>>> {
    let input = raw
        .strip_prefix(b"{")
        .and_then(|raw| raw.strip_suffix(b"}"))
        .ok_or(MojoError::InvalidInput)?;
    let closing_index = raw.len() - 1;
    let mut rest = skip_whitespace(input);
    Ok(std::iter::from_fn(move || {
        let current = std::mem::take(&mut rest);
        if current.is_empty() {
            return None;
        }
        Some((|| {
            let tail = scan_string(current).ok_or(MojoError::InvalidInput)?;
            let key = closing_index - current.len()..closing_index - tail.len();
            let after_colon = skip_whitespace(tail)
                .strip_prefix(b":")
                .ok_or(MojoError::InvalidInput)?;
            let (member, after_member) = value_span(after_colon, closing_index, depth)?;
            rest = after_member;
            Ok((key, member))
        })())
    }))
}

pub(crate) fn array_spans(
    raw: &[u8],
    depth: usize,
) -> Result<impl Iterator<Item = Result<Range<usize>>>> {
    let input = raw
        .strip_prefix(b"[")
        .and_then(|raw| raw.strip_suffix(b"]"))
        .ok_or(MojoError::InvalidInput)?;
    let closing_index = raw.len() - 1;
    let mut rest = skip_whitespace(input);
    Ok(std::iter::from_fn(move || {
        let current = std::mem::take(&mut rest);
        if current.is_empty() {
            return None;
        }
        Some(
            value_span(current, closing_index, depth).map(|(item, tail)| {
                rest = tail;
                item
            }),
        )
    }))
}

pub(crate) fn object_members(
    raw: &str,
    depth: usize,
) -> Result<impl Iterator<Item = Result<(&str, &str)>>> {
    Ok(object_spans(raw.as_bytes(), depth)?
        .map(move |spans| spans.map(|(key, member)| (&raw[key], &raw[member]))))
}

pub(crate) fn array_entries(raw: &str, depth: usize) -> Result<impl Iterator<Item = Result<&str>>> {
    Ok(array_spans(raw.as_bytes(), depth)?.map(move |span| span.map(|span| &raw[span])))
}

pub(crate) fn string_body(token: &str) -> Option<&str> {
    token.strip_prefix('"')?.strip_suffix('"')
}

/// Parse a digit-only integer from its original JSON token.
#[cfg(feature = "mojo-runtime")]
pub(crate) fn unsigned_integer(token: &str) -> Option<u64> {
    if token.bytes().all(|byte| byte.is_ascii_digit()) {
        token.parse().ok()
    } else {
        None
    }
}

/// Validates one raw object, allowing leading JSON space and requiring the closing brace at EOF.
#[cfg(feature = "mojo-rich")]
pub(crate) fn exact_object(raw: &str) -> Option<&str> {
    let span = super::root_value_span(raw.as_bytes()).filter(|span| span.end == raw.len())?;
    let object = &raw[span];
    object.starts_with('{').then_some(object)
}

/// Match original key spellings and keep the last value for each requested field.
#[cfg(feature = "mojo-rich")]
pub(crate) fn last_members<'a, const N: usize>(
    object: &'a str,
    names: [&str; N],
) -> [Option<&'a str>; N] {
    let mut selected = [None; N];
    let Ok(members) = object_members(object, 0) else {
        return selected;
    };
    for member in members {
        let Ok((key, value)) = member else {
            return [None; N];
        };
        let key = string_body(key).unwrap_or_default();
        if let Some(index) = names.iter().position(|name| *name == key) {
            selected[index] = Some(value);
        }
    }
    selected
}

/// Match the original key spelling and select the last duplicate.
pub(crate) fn last_member_span(object: &[u8], key: &[u8]) -> Option<Range<usize>> {
    let mut selected = None;
    for member in object_spans(object, 0).ok()? {
        let (name, value) = member.ok()?;
        let name = object[name].strip_prefix(b"\"")?.strip_suffix(b"\"")?;
        if name == key {
            selected = Some(value);
        }
    }
    selected
}

#[cfg(feature = "mojo-runtime")]
pub(crate) fn last_member<'a>(object: &'a str, key: &str) -> Option<&'a str> {
    Some(&object[last_member_span(object.as_bytes(), key.as_bytes())?])
}

/// Tests decoded string content and stops once a nonblank character is found.
#[cfg(feature = "mojo-runtime")]
pub(crate) fn nonblank_string(token: &str) -> bool {
    let Some(mut text) = string_body(token) else {
        return false;
    };
    while let Some(ch) = text.chars().next() {
        let tail = &text[ch.len_utf8()..];
        let (decoded, tail) = if ch == '\\' {
            let Some((decoded, rest)) = super::escaped_char(tail.as_bytes()) else {
                return false;
            };
            (decoded, &tail[tail.len() - rest.len()..])
        } else {
            (ch, tail)
        };
        if !decoded.is_whitespace() {
            return true;
        }
        text = tail;
    }
    false
}
