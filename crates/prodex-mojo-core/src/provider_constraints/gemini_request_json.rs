use crate::MojoError::{self, Capacity};
use crate::json_scan::{consume_literal_codepoint, consume_unicode_unit, raw::last_member_span};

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

pub(super) fn string_has_non_space(token: &[u8]) -> bool {
    let Some(mut raw) = token
        .strip_prefix(b"\"")
        .and_then(|raw| raw.strip_suffix(b"\""))
    else {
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
        if !matches!(codepoint, 28..=31)
            && !char::from_u32(codepoint).is_some_and(char::is_whitespace)
        {
            return true;
        }
        raw = rest;
    }
    false
}
