//! Bounded structural scanning for provider JSON fragments.

#[cfg(any(feature = "mojo-runtime", feature = "mojo-provider-constraints"))]
pub(crate) mod output;
#[cfg(any(feature = "mojo-runtime", feature = "mojo-provider-constraints"))]
pub(crate) mod raw;
#[cfg(any(feature = "mojo-runtime", feature = "mojo-provider-constraints"))]
pub(crate) mod strict;

mod escapes;
#[cfg(any(feature = "mojo-rich", feature = "mojo-provider-constraints"))]
pub(crate) use escapes::consume_literal_codepoint;
#[cfg(feature = "mojo-runtime")]
pub(crate) use escapes::write_escaped_json_string;
#[cfg(feature = "mojo-provider-constraints")]
pub(crate) use escapes::{consume_legacy_codepoint, legacy_unicode_space, trim_legacy_whitespace};
pub(crate) use escapes::{consume_unicode_unit, escaped_char};

#[cfg(any(feature = "mojo-rich", feature = "mojo-provider-constraints"))]
pub(crate) fn root_value_span(raw: &[u8]) -> Option<std::ops::Range<usize>> {
    let input = skip_whitespace(raw);
    let tail = scan_value(input, 0)?;
    skip_whitespace(tail)
        .is_empty()
        .then_some(raw.len() - input.len()..raw.len() - tail.len())
}

pub(crate) const MAX_DEPTH: usize = 256;

fn is_json_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

pub(crate) fn skip_whitespace(bytes: &[u8]) -> &[u8] {
    let end = bytes
        .iter()
        .position(|&byte| !is_json_whitespace(byte))
        .unwrap_or(bytes.len());
    &bytes[end..]
}

pub(crate) fn scan_string(bytes: &[u8]) -> Option<&[u8]> {
    let mut rest = bytes.strip_prefix(b"\"")?;
    while let Some((&byte, tail)) = rest.split_first() {
        match byte {
            b'\\' => {
                let (_, escaped_tail) = tail.split_first()?;
                rest = escaped_tail;
            }
            b'"' => return Some(tail),
            0..=31 => return None,
            _ => rest = tail,
        }
    }
    None
}

// This is a structural scanner over the provider codec's JSON. Primitive
// syntax and escape contents remain with the caller's JSON decoder.
pub(crate) fn scan_value(bytes: &[u8], depth: usize) -> Option<&[u8]> {
    scan_value_with_limit::<MAX_DEPTH>(bytes, depth)
}

pub(crate) fn scan_value_with_limit<const LIMIT: usize>(
    bytes: &[u8],
    depth: usize,
) -> Option<&[u8]> {
    if depth > LIMIT {
        return None;
    }
    let bytes = skip_whitespace(bytes);
    let (&opening, tail) = bytes.split_first()?;
    match opening {
        b'"' => return scan_string(bytes),
        b'[' | b'{' => {}
        _ => {
            let end = bytes
                .iter()
                .position(|&byte| is_json_whitespace(byte) || matches!(byte, b',' | b']' | b'}'))
                .unwrap_or(bytes.len());
            return (end != 0).then_some(&bytes[end..]);
        }
    }

    let object = opening == b'{';
    let closing = if object { b'}' } else { b']' };
    let mut rest = skip_whitespace(tail);
    if let Some(tail) = rest.strip_prefix(&[closing]) {
        return Some(tail);
    }
    loop {
        if object {
            rest = skip_whitespace(scan_string(rest)?).strip_prefix(b":")?;
        }
        rest = skip_whitespace(scan_value_with_limit::<LIMIT>(rest, depth + 1)?);
        let (&separator, tail) = rest.split_first()?;
        if separator == closing {
            return Some(tail);
        }
        if separator != b',' {
            return None;
        }
        rest = skip_whitespace(tail);
    }
}
