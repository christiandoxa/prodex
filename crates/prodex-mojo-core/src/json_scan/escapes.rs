//! JSON escape decoding shared by structural provider scans.

/// Decode literal bytes using the provider's structural UTF-8 width and masks.
#[cfg(feature = "mojo-provider-constraints")]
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
