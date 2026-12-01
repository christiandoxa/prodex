//! Mask email tokens and long digit groups in gateway diagnostic text.

use std::ops::Range;

use super::{REDACTED, redaction_redact_secret_like_text};

pub(super) fn redact(value: &str) -> String {
    let value = redaction_redact_secret_like_text(value);
    let value = redact_email_tokens(&value);
    redact_long_digit_groups(&value)
}

fn redact_email_tokens(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut copied = 0;
    while let Some(range) = next_email(value, copied) {
        output.push_str(&value[copied..range.start]);
        output.push_str(REDACTED);
        copied = range.end;
    }
    output.push_str(&value[copied..]);
    output
}

pub(super) fn next_email(value: &str, mut cursor: usize) -> Option<Range<usize>> {
    let bytes = value.as_bytes();
    while cursor < bytes.len() {
        if !email_token_byte(bytes[cursor]) {
            cursor += 1;
            continue;
        }
        let start = cursor;
        while cursor < bytes.len() && email_token_byte(bytes[cursor]) {
            cursor += 1;
        }
        // ASCII runs begin and end at UTF-8 boundaries.
        let token = &value[start..cursor];
        if token.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains('.')
                && domain.split('.').all(|part| !part.is_empty())
        }) {
            return Some(start..cursor);
        }
    }
    None
}

fn email_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'%' | b'+' | b'-' | b'@')
}

fn redact_long_digit_groups(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut cursor = 0;
    let mut copied = 0;
    while cursor < bytes.len() {
        if let Some(end) = canonical_uuid_end(bytes, cursor) {
            cursor = end;
            continue;
        }
        if !digit_group_byte(bytes[cursor]) {
            cursor += 1;
            continue;
        }
        let start = cursor;
        cursor += 1;
        while cursor < bytes.len()
            && digit_group_byte(bytes[cursor])
            && canonical_uuid_end(bytes, cursor).is_none()
        {
            cursor += 1;
        }
        let digits = bytes[start..cursor]
            .iter()
            .filter(|byte| byte.is_ascii_digit())
            .count();
        if (13..=19).contains(&digits) {
            output.push_str(&value[copied..start]);
            output.push_str(REDACTED);
            copied = cursor;
        }
    }
    output.push_str(&value[copied..]);
    output
}

fn digit_group_byte(byte: u8) -> bool {
    byte.is_ascii_digit() || matches!(byte, b' ' | b'-')
}

fn canonical_uuid_end(bytes: &[u8], start: usize) -> Option<usize> {
    const UUID_LEN: usize = 36;

    let end = start.checked_add(UUID_LEN)?;
    let candidate = bytes.get(start..end)?;
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric()
        || bytes.get(end).is_some_and(u8::is_ascii_alphanumeric)
    {
        return None;
    }
    candidate
        .iter()
        .enumerate()
        .all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
        .then_some(end)
}
