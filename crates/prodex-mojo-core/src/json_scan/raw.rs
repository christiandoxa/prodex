//! Iterate the original slices of a structurally scanned JSON fragment.

use super::{scan_string, scan_value, skip_whitespace};
use crate::MojoError;

type Result<T> = std::result::Result<T, MojoError>;

pub(crate) fn trim_start(raw: &str) -> &str {
    &raw[raw.len() - skip_whitespace(raw.as_bytes()).len()..]
}

fn value(raw: &str, depth: usize) -> Result<(&str, &str)> {
    let raw = trim_start(raw);
    let tail = scan_value(raw.as_bytes(), depth).ok_or(MojoError::InvalidInput)?;
    let (value, rest) = raw.split_at(raw.len() - tail.len());
    let rest = trim_start(rest);
    if rest.is_empty() {
        return Ok((value, ""));
    }
    let rest = rest.strip_prefix(',').ok_or(MojoError::InvalidInput)?;
    Ok((value, trim_start(rest)))
}

pub(crate) fn object_members(
    raw: &str,
    depth: usize,
) -> Result<impl Iterator<Item = Result<(&str, &str)>>> {
    let input = raw
        .strip_prefix('{')
        .and_then(|raw| raw.strip_suffix('}'))
        .ok_or(MojoError::InvalidInput)?;
    let mut rest = trim_start(input);
    Ok(std::iter::from_fn(move || {
        let current = std::mem::take(&mut rest);
        if current.is_empty() {
            return None;
        }
        Some((|| {
            let tail = scan_string(current.as_bytes()).ok_or(MojoError::InvalidInput)?;
            let (key, after_key) = current.split_at(current.len() - tail.len());
            let after_colon = trim_start(after_key)
                .strip_prefix(':')
                .ok_or(MojoError::InvalidInput)?;
            let (member, after_member) = value(after_colon, depth)?;
            rest = after_member;
            Ok((key, member))
        })())
    }))
}

pub(crate) fn array_entries(raw: &str, depth: usize) -> Result<impl Iterator<Item = Result<&str>>> {
    let input = raw
        .strip_prefix('[')
        .and_then(|raw| raw.strip_suffix(']'))
        .ok_or(MojoError::InvalidInput)?;
    let mut rest = trim_start(input);
    Ok(std::iter::from_fn(move || {
        let current = std::mem::take(&mut rest);
        if current.is_empty() {
            return None;
        }
        Some(value(current, depth).map(|(item, tail)| {
            rest = tail;
            item
        }))
    }))
}

pub(crate) fn string_body(token: &str) -> Option<&str> {
    token.strip_prefix('"')?.strip_suffix('"')
}

/// Match the original key spelling and select the last duplicate.
pub(crate) fn last_member<'a>(object: &'a str, key: &str) -> Option<&'a str> {
    let mut selected = None;
    for member in object_members(object, 0).ok()? {
        let (name, value) = member.ok()?;
        if string_body(name) == Some(key) {
            selected = Some(value);
        }
    }
    selected
}
