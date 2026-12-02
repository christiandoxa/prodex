use std::borrow::Cow;

use crate::KernelError::{self, InvalidInput};
use crate::json_scan::{
    MAX_DEPTH, consume_literal_codepoint, consume_unicode_unit, escaped_char, legacy_unicode_space,
    raw::{array_spans, last_member_span, object_spans},
};

pub(super) use crate::json_scan::output::JsonOutput;

pub(super) fn member<'a>(object: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    Some(&object[last_member_span(object, key)?])
}

pub(super) fn string_body(token: &[u8]) -> Option<&[u8]> {
    token.strip_prefix(b"\"")?.strip_suffix(b"\"")
}

pub(super) fn string_has_non_space(token: &[u8]) -> bool {
    let Some(mut raw) = string_body(token) else {
        return false;
    };
    while let Some((&first, tail)) = raw.split_first() {
        let (codepoint, rest) = if first == b'\\' {
            match tail.split_first() {
                Some((b'n' | b't' | b'r' | b'f', rest)) => {
                    raw = rest;
                    continue;
                }
                Some((b'u', hex)) => {
                    let Some((value, rest)) = consume_unicode_unit(hex) else {
                        return true;
                    };
                    (u32::from(value), rest)
                }
                _ => return true,
            }
        } else {
            let Some(decoded) = consume_literal_codepoint(raw) else {
                return true;
            };
            decoded
        };
        if !legacy_unicode_space(codepoint) {
            return true;
        }
        raw = rest;
    }
    false
}

pub(super) fn write_sanitized_schema(
    output: &mut JsonOutput,
    source: &[u8],
    depth: usize,
) -> Result<(), KernelError> {
    if depth > MAX_DEPTH || source.is_empty() {
        return Err(InvalidInput);
    }
    match source[0] {
        b'[' => {
            output.append(b"[")?;
            let start = output.position();
            for item in array_spans(source, depth + 1)? {
                let item = &source[item?];
                output.separator(start)?;
                write_sanitized_schema(output, item, depth + 1)?;
            }
            output.append(b"]")
        }
        b'{' => {
            output.append(b"{")?;
            let start = output.position();
            for entry in object_spans(source, depth + 1)? {
                let (key, value) = entry?;
                let key = &source[key];
                if matches!(
                    key,
                    b"\"strict\"" | b"\"$schema\"" | b"\"additionalProperties\""
                ) {
                    continue;
                }
                output.field(start, key)?;
                output.append(b":")?;
                write_sanitized_schema(output, &source[value], depth + 1)?;
            }
            output.append(b"}")
        }
        _ => output.append(source),
    }
}

// Decode escapes strictly and retain literal bytes for the structural scan.
pub(super) fn decode_string_bytes(raw: &[u8]) -> Option<Cow<'_, [u8]>> {
    let raw = string_body(raw)?;
    if !raw.contains(&b'\\') {
        return Some(Cow::Borrowed(raw));
    }

    let mut decoded = Vec::with_capacity(raw.len());
    let mut remaining = raw;
    while let Some(escape) = remaining.iter().position(|&byte| byte == b'\\') {
        decoded.extend_from_slice(&remaining[..escape]);
        let (character, tail) = escaped_char(&remaining[escape + 1..])?;
        decoded.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
        remaining = tail;
    }
    decoded.extend_from_slice(remaining);
    Some(Cow::Owned(decoded))
}
