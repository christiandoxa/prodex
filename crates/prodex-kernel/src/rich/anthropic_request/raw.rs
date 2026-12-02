use crate::KernelError;
use crate::json_scan::{scan_string, scan_value_with_limit, skip_whitespace};

const MAX_DEPTH: usize = 128;

/// The legacy boundary permits structural JSON fragments and leading space.
/// Trailing space and a depth above the Anthropic bound are rejected.
pub(super) fn valid(raw: &str) -> bool {
    raw.is_empty()
        || scan_value_with_limit::<MAX_DEPTH>(raw.as_bytes(), 0).is_some_and(<[_]>::is_empty)
}

fn trim_start(raw: &str) -> &str {
    &raw[raw.len() - skip_whitespace(raw.as_bytes()).len()..]
}

fn take_value(raw: &str) -> Option<(&str, &str)> {
    let tail = scan_value_with_limit::<MAX_DEPTH>(raw.as_bytes(), 0)?;
    Some(raw.split_at(raw.len() - tail.len()))
}

pub(super) fn is_string(raw: &str) -> bool {
    raw.strip_prefix('"')
        .is_some_and(|body| body.ends_with('"'))
}

pub(super) fn unsigned_digits(raw: &str) -> Option<u64> {
    raw.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| raw.parse().ok())
        .flatten()
}

pub(super) fn unsigned(raw: &str) -> Option<u64> {
    unsigned_digits(raw).filter(|&number| number != 0 || raw == "0")
}

/// Match the first original key spelling. Streaming search queries can contain
/// only a partial object body, so a found member needs no following delimiter.
pub(super) fn field<'a>(object: &'a str, key: &str) -> Option<&'a str> {
    let mut rest = trim_start(object.strip_prefix('{')?.strip_suffix('}')?);
    while !rest.is_empty() {
        let after_key = scan_string(rest.as_bytes())?;
        let (name, after_key) = rest.split_at(rest.len() - after_key.len());
        let value_start = trim_start(trim_start(after_key).strip_prefix(':')?);
        let (value, after_value) = take_value(value_start)?;
        if name == key {
            return Some(value);
        }
        rest = trim_start(trim_start(after_value).strip_prefix(',')?);
    }
    None
}

pub(super) fn items(raw: &str) -> Option<impl Iterator<Item = Result<&str, KernelError>>> {
    let mut rest = trim_start(raw.strip_prefix('[')?.strip_suffix(']')?);
    Some(std::iter::from_fn(move || {
        let raw = std::mem::take(&mut rest);
        if raw.is_empty() {
            return None;
        }
        Some(
            take_value(raw)
                .map(|(value, tail)| {
                    rest = trim_start(tail).strip_prefix(',').map_or("", trim_start);
                    value
                })
                .ok_or(KernelError::InvalidInput),
        )
    }))
}
