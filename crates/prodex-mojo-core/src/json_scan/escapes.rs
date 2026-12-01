//! JSON string escapes shared by provider scans and writers.

/// Decode literal bytes using the provider's structural UTF-8 width and masks.
#[cfg(any(feature = "mojo-rich", feature = "mojo-provider-constraints"))]
pub(crate) fn consume_literal_codepoint(input: &[u8]) -> Option<(u32, &[u8])> {
    let (&byte, tail) = input.split_first()?;
    let (width, mask) = match byte {
        0..=127 => return Some((u32::from(byte), tail)),
        128..=223 => (2, 31),
        224..=239 => (3, 15),
        _ => (4, 7),
    };
    let (bytes, tail) = tail.split_at_checked(width - 1)?;
    let codepoint = bytes.iter().fold(u32::from(byte & mask), |value, byte| {
        (value << 6) | u32::from(byte & 63)
    });
    Some((codepoint, tail))
}

pub(crate) fn consume_unicode_unit(input: &[u8]) -> Option<(u16, &[u8])> {
    let (digits, tail) = input.split_first_chunk::<4>()?;
    let mut unit = 0_u16;
    for &digit in digits {
        unit = unit * 16 + char::from(digit).to_digit(16)? as u16;
    }
    Some((unit, tail))
}

fn unicode_escape(tail: &[u8]) -> Option<(char, &[u8])> {
    let (unit, tail) = consume_unicode_unit(tail)?;
    if !(0xd800..=0xdbff).contains(&unit) {
        return Some((char::from_u32(u32::from(unit))?, tail));
    }
    let (low, tail) = consume_unicode_unit(tail.strip_prefix(b"\\u")?)?;
    if !(0xdc00..=0xdfff).contains(&low) {
        return None;
    }
    let codepoint = 0x10000 + (u32::from(unit - 0xd800) << 10) + u32::from(low - 0xdc00);
    Some((char::from_u32(codepoint)?, tail))
}

pub(crate) fn escaped_char(tail: &[u8]) -> Option<(char, &[u8])> {
    let (&escape, rest) = tail.split_first()?;
    let decoded = match escape {
        b'"' | b'\\' | b'/' => char::from(escape),
        b'b' => '\x08',
        b'f' => '\x0c',
        b'n' => '\n',
        b'r' => '\r',
        b't' => '\t',
        b'u' => return unicode_escape(rest),
        _ => return None,
    };
    Some((decoded, rest))
}

#[cfg(feature = "mojo-provider-constraints")]
fn unicode_codepoint(tail: &[u8]) -> Option<(u32, &[u8])> {
    let (unit, tail) = consume_unicode_unit(tail)?;
    if (0xd800..=0xdbff).contains(&unit)
        && tail.len() >= 6
        && let Some(remainder) = tail.strip_prefix(b"\\u")
    {
        let (low, rest) = consume_unicode_unit(remainder)?;
        if (0xdc00..=0xdfff).contains(&low) {
            return Some((
                0x10000 + (u32::from(unit - 0xd800) << 10) + u32::from(low - 0xdc00),
                rest,
            ));
        }
    }
    Some((u32::from(unit), tail))
}

#[cfg(feature = "mojo-provider-constraints")]
pub(crate) fn consume_legacy_codepoint(input: &[u8]) -> Option<(u32, &[u8])> {
    let (&byte, tail) = input.split_first()?;
    if byte == b'\\' {
        let (&escape, tail) = tail.split_first()?;
        let decoded = match escape {
            b'u' => return unicode_codepoint(tail),
            b'b' => 8,
            b'f' => 12,
            b'n' => 10,
            b'r' => 13,
            b't' => 9,
            // Classifiers use the provider's structural escape rules.
            _ => u32::from(escape),
        };
        return Some((decoded, tail));
    }
    consume_literal_codepoint(input)
}

#[cfg(feature = "mojo-provider-constraints")]
pub(crate) fn legacy_unicode_space(value: u32) -> bool {
    matches!(value, 28..=31) || char::from_u32(value).is_some_and(char::is_whitespace)
}

#[cfg(feature = "mojo-provider-constraints")]
pub(crate) fn trim_legacy_whitespace(input: &[u8]) -> Option<&[u8]> {
    let mut text = input;
    let mut start = None;
    let mut end = 0;
    while !text.is_empty() {
        let (value, tail) = consume_legacy_codepoint(text)?;
        if !legacy_unicode_space(value) {
            start.get_or_insert(input.len() - text.len());
            end = input.len() - tail.len();
        }
        text = tail;
    }
    Some(&input[start?..end])
}

#[cfg(feature = "mojo-runtime")]
pub(crate) fn write_escaped_json_string(
    output: &mut impl std::fmt::Write,
    value: &str,
) -> std::fmt::Result {
    let mut start = 0;
    for (index, byte) in value.bytes().enumerate() {
        let replacement = match byte {
            b'"' => r#"\""#,
            b'\\' => r"\\",
            8 => r"\b",
            9 => r"\t",
            10 => r"\n",
            12 => r"\f",
            13 => r"\r",
            0..=31 => {
                output.write_str(&value[start..index])?;
                write!(output, "\\u{byte:04x}")?;
                start = index + 1;
                continue;
            }
            _ => continue,
        };
        output.write_str(&value[start..index])?;
        output.write_str(replacement)?;
        start = index + 1;
    }
    output.write_str(&value[start..])
}
