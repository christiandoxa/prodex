//! Bounded diagnostic masking for field assignments, auth schemes, and prefixed tokens.

use super::{REDACTED, redaction_key_looks_sensitive};

pub(super) fn redact(value: &str) -> Option<String> {
    let limit = value.len().checked_mul(3)?.checked_add(32)?;
    let value = redact_fields(value, limit)?;
    let value = redact_authorization(&value, limit)?;
    redact_api_keys(&value, limit)
}

struct RedactedText {
    text: String,
    limit: usize,
}

impl RedactedText {
    fn new(input_len: usize, limit: usize) -> Option<Self> {
        let mut text = String::new();
        text.try_reserve_exact(input_len).ok()?;
        Some(Self { text, limit })
    }

    fn push(&mut self, value: &str) -> Option<()> {
        let required = self.text.len().checked_add(value.len())?;
        if required > self.limit {
            return None;
        }
        let capacity = self.text.capacity();
        if required > capacity {
            let target = capacity.saturating_mul(2).max(required).min(self.limit);
            self.text.try_reserve_exact(target - self.text.len()).ok()?;
        }
        self.text.push_str(value);
        Some(())
    }

    fn finish(mut self, remainder: &str) -> Option<String> {
        self.push(remainder)?;
        Some(self.text)
    }
}

fn redact_fields(value: &str, limit: usize) -> Option<String> {
    let bytes = value.as_bytes();
    let mut output = RedactedText::new(bytes.len(), limit)?;
    let mut copied = 0;
    let mut cursor = 0;
    while cursor < bytes.len() {
        if let Some((key, after_key)) = field_name(value, cursor) {
            let separator = skip_ascii_whitespace(bytes, after_key);
            if matches!(bytes.get(separator), Some(b':' | b'=')) {
                if redaction_key_looks_sensitive(key) {
                    let start = skip_ascii_whitespace(bytes, separator + 1);
                    output.push(&value[copied..start])?;
                    cursor = redact_field_value(value, key, start, &mut output)?;
                    copied = cursor;
                } else {
                    cursor = after_key;
                }
                continue;
            }
            if !matches!(bytes[cursor], b'"' | b'\'') {
                cursor = after_key;
                continue;
            }
        }
        cursor += 1;
    }
    output.finish(&value[copied..])
}

fn field_name(value: &str, index: usize) -> Option<(&str, usize)> {
    let bytes = value.as_bytes();
    let first = *bytes.get(index)?;
    if matches!(first, b'"' | b'\'') {
        let start = index + 1;
        let end = closing_quote(bytes, start, first)?;
        return Some((&value[start..end], end + 1));
    }
    let end = unquoted_field_end(bytes, index)?;
    Some((&value[index..end], end))
}

pub(super) fn unquoted_field_end(bytes: &[u8], index: usize) -> Option<usize> {
    let first = *bytes.get(index)?;
    if !first.is_ascii_alphabetic() && !matches!(first, b'_' | b'-') {
        return None;
    }
    let mut end = index + 1;
    while bytes
        .get(end)
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        end += 1;
    }
    Some(end)
}

fn redact_field_value(
    value: &str,
    key: &str,
    start: usize,
    output: &mut RedactedText,
) -> Option<usize> {
    let bytes = value.as_bytes();
    if key
        .as_bytes()
        .windows(6)
        .any(|part| part.eq_ignore_ascii_case(b"cookie"))
    {
        output.push(REDACTED)?;
        let length = bytes[start..]
            .iter()
            .position(|byte| matches!(byte, b'\r' | b'\n'))
            .unwrap_or(bytes.len() - start);
        return Some(start + length);
    }

    if let Some(&quote @ (b'"' | b'\'')) = bytes.get(start) {
        let delimiter = &value[start..start + 1];
        output.push(delimiter)?;
        output.push(REDACTED)?;
        output.push(delimiter)?;
        return Some(closing_quote(bytes, start + 1, quote).map_or(bytes.len(), |end| end + 1));
    }

    if let Some(scheme) = authorization_scheme(bytes, start) {
        let scheme_end = start + scheme.len();
        let token_start = skip_ascii_whitespace(bytes, scheme_end);
        let end = secret_token_end(bytes, token_start);
        if token_start > scheme_end && end > token_start {
            output.push(&value[start..scheme_end])?;
            output.push(" ")?;
            output.push(REDACTED)?;
            return Some(end);
        }
    }

    output.push(REDACTED)?;
    Some(secret_token_end(bytes, start))
}

fn closing_quote(bytes: &[u8], mut cursor: usize, quote: u8) -> Option<usize> {
    while let Some(&byte) = bytes.get(cursor) {
        if byte == quote {
            return Some(cursor);
        }
        cursor += if byte == b'\\' { 2 } else { 1 };
    }
    None
}

fn redact_authorization(value: &str, limit: usize) -> Option<String> {
    let bytes = value.as_bytes();
    let mut output = RedactedText::new(bytes.len(), limit)?;
    let mut copied = 0;
    let mut cursor = 0;
    while cursor < bytes.len() {
        if ascii_boundary_before(bytes, cursor)
            && let Some(scheme) = authorization_scheme(bytes, cursor)
        {
            let scheme_end = cursor + scheme.len();
            let start = skip_ascii_whitespace(bytes, scheme_end);
            let end = secret_token_end(bytes, start);
            if start > scheme_end && end > start {
                output.push(&value[copied..start])?;
                output.push(REDACTED)?;
                cursor = end;
                copied = end;
                continue;
            }
        }
        cursor += 1;
    }
    output.finish(&value[copied..])
}

fn redact_api_keys(value: &str, limit: usize) -> Option<String> {
    let bytes = value.as_bytes();
    let mut output = RedactedText::new(bytes.len(), limit)?;
    let mut copied = 0;
    let mut cursor = 0;
    while cursor < bytes.len() {
        if ascii_boundary_before(bytes, cursor)
            && let Some(prefix) = api_key_prefix(bytes, cursor)
        {
            let end = secret_token_end(bytes, cursor);
            if end - cursor >= prefix.len() + 8 {
                output.push(&value[copied..cursor])?;
                output.push(prefix)?;
                output.push(REDACTED)?;
                cursor = end;
                copied = end;
                continue;
            }
        }
        cursor += 1;
    }
    output.finish(&value[copied..])
}

pub(super) fn api_key_prefix(bytes: &[u8], index: usize) -> Option<&'static str> {
    const PREFIXES: [&str; 7] = [
        "sk-proj-", "sk-ant-", "sk-live-", "sk_test_", "sk_live_", "sk-", "sk_",
    ];

    PREFIXES
        .into_iter()
        .find(|prefix| starts_with_ascii_case(bytes, index, prefix))
}

fn authorization_scheme(bytes: &[u8], index: usize) -> Option<&'static str> {
    ["Bearer", "Basic", "Token"]
        .into_iter()
        .find(|scheme| starts_with_ascii_case(bytes, index, scheme))
}

pub(super) fn starts_with_ascii_case(bytes: &[u8], index: usize, prefix: &str) -> bool {
    bytes
        .get(index..)
        .and_then(|suffix| suffix.get(..prefix.len()))
        .is_some_and(|candidate| candidate.eq_ignore_ascii_case(prefix.as_bytes()))
}

pub(super) fn ascii_boundary_before(bytes: &[u8], index: usize) -> bool {
    index == 0 || !bytes[index - 1].is_ascii_alphanumeric()
}

fn ascii_whitespace(byte: u8) -> bool {
    byte.is_ascii_whitespace() || byte == 0x0b
}

pub(super) fn skip_ascii_whitespace(bytes: &[u8], mut cursor: usize) -> usize {
    while bytes
        .get(cursor)
        .is_some_and(|&byte| ascii_whitespace(byte))
    {
        cursor += 1;
    }
    cursor
}

pub(super) fn secret_token_end(bytes: &[u8], mut cursor: usize) -> usize {
    while let Some(&byte) = bytes.get(cursor) {
        if ascii_whitespace(byte)
            || matches!(byte, b'"' | b'\'' | b',' | b'}' | b']' | b')' | b';' | b'&')
        {
            break;
        }
        cursor += 1;
    }
    cursor
}
