//! JSON escape decoding shared by structural provider scans.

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
