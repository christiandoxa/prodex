use std::borrow::Cow;

use crate::MojoError::{self, Capacity, InvalidInput};
use crate::json_scan::{
    MAX_DEPTH, consume_literal_codepoint, consume_unicode_unit, escaped_char, legacy_unicode_space,
    raw::{array_spans, last_member_span, object_spans},
};

/// Writes original JSON fragments within the operation's output byte limit.
pub(super) struct JsonOutput {
    bytes: Vec<u8>,
    capacity: usize,
}

impl JsonOutput {
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            bytes: Vec::new(),
            capacity,
        }
    }

    pub(super) fn position(&self) -> usize {
        self.bytes.len()
    }

    pub(super) fn truncate(&mut self, position: usize) {
        self.bytes.truncate(position);
    }

    pub(super) fn written_from(&self, position: usize) -> &[u8] {
        &self.bytes[position..]
    }

    pub(super) fn append(&mut self, value: &[u8]) -> Result<(), MojoError> {
        if value.len() > self.capacity - self.bytes.len() {
            return Err(Capacity);
        }
        self.bytes.extend_from_slice(value);
        Ok(())
    }

    pub(super) fn separator(&mut self, start: usize) -> Result<(), MojoError> {
        if self.bytes.len() != start {
            self.append(b",")?;
        }
        Ok(())
    }

    pub(super) fn field(&mut self, start: usize, key: &[u8]) -> Result<(), MojoError> {
        self.separator(start)?;
        self.append(key)
    }

    pub(super) fn raw_field(
        &mut self,
        start: usize,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), MojoError> {
        self.field(start, key)?;
        self.append(value)
    }

    pub(super) fn finish(self, write: Result<(), MojoError>) -> Result<Vec<u8>, MojoError> {
        match write {
            Ok(()) => Ok(self.bytes),
            Err(_) if self.bytes.len() == self.capacity => Err(Capacity),
            Err(error) => Err(error),
        }
    }
}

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
) -> Result<(), MojoError> {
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
