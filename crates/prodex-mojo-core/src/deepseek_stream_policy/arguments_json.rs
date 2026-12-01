//! Validate DeepSeek's streamed JSON arguments without materializing values.

const MAX_DEPTH: usize = 127;

pub(super) fn is_valid(arguments: &str) -> bool {
    consume_value(arguments.as_bytes(), 0)
        .is_some_and(|remaining| skip_whitespace(remaining).is_empty())
}

fn skip_whitespace(input: &[u8]) -> &[u8] {
    let end = input
        .iter()
        .position(|&byte| !matches!(byte, b' ' | b'\t' | b'\n' | b'\r'))
        .unwrap_or(input.len());
    &input[end..]
}

fn consume_value(input: &[u8], depth: usize) -> Option<&[u8]> {
    let input = skip_whitespace(input);
    match *input.first()? {
        b'"' => consume_string(input),
        b't' => input.strip_prefix(b"true"),
        b'f' => input.strip_prefix(b"false"),
        b'n' => input.strip_prefix(b"null"),
        b'[' | b'{' if depth < MAX_DEPTH => consume_container(input, depth),
        b'[' | b'{' => None,
        _ => consume_number(input),
    }
}

fn consume_container(input: &[u8], depth: usize) -> Option<&[u8]> {
    let (&opening, tail) = input.split_first()?;
    let object = opening == b'{';
    let closing = if object { b'}' } else { b']' };
    let mut remaining = skip_whitespace(tail);
    if let Some(tail) = remaining.strip_prefix(&[closing]) {
        return Some(tail);
    }

    loop {
        if object {
            remaining = skip_whitespace(consume_string(remaining)?).strip_prefix(b":")?;
        }
        remaining = skip_whitespace(consume_value(remaining, depth + 1)?);
        let (&delimiter, tail) = remaining.split_first()?;
        if delimiter == closing {
            return Some(tail);
        }
        if delimiter != b',' {
            return None;
        }
        remaining = skip_whitespace(tail);
    }
}

fn consume_string(input: &[u8]) -> Option<&[u8]> {
    let mut remaining = input.strip_prefix(b"\"")?;
    while let Some((&byte, tail)) = remaining.split_first() {
        remaining = tail;
        match byte {
            b'"' => return Some(remaining),
            0..=31 => return None,
            b'\\' => {
                let (&escape, tail) = remaining.split_first()?;
                remaining = match escape {
                    b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => tail,
                    b'u' => consume_unicode_escape(tail)?,
                    _ => return None,
                };
            }
            _ => {}
        }
    }
    None
}

fn consume_unicode_escape(input: &[u8]) -> Option<&[u8]> {
    let (unit, tail) = consume_unicode_unit(input)?;
    match unit {
        0xd800..=0xdbff => {
            let (low_surrogate, tail) = consume_unicode_unit(tail.strip_prefix(b"\\u")?)?;
            (0xdc00..=0xdfff).contains(&low_surrogate).then_some(tail)
        }
        0xdc00..=0xdfff => None,
        _ => Some(tail),
    }
}

fn consume_unicode_unit(input: &[u8]) -> Option<(u16, &[u8])> {
    let (digits, tail) = input.split_first_chunk::<4>()?;
    let mut unit = 0_u16;
    for &digit in digits {
        unit = unit * 16 + char::from(digit).to_digit(16)? as u16;
    }
    Some((unit, tail))
}

fn split_digits(input: &[u8]) -> (&[u8], &[u8]) {
    let end = input
        .iter()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(input.len());
    input.split_at(end)
}

fn consume_number(input: &[u8]) -> Option<&[u8]> {
    let magnitude = input.strip_prefix(b"-").unwrap_or(input);
    let (integer, remaining) = split_digits(magnitude);
    if integer.is_empty() || (integer.len() > 1 && integer.starts_with(b"0")) {
        return None;
    }
    let (fraction, remaining) = if let Some(tail) = remaining.strip_prefix(b".") {
        let (digits, tail) = split_digits(tail);
        if digits.is_empty() {
            return None;
        }
        (digits, tail)
    } else {
        (&[][..], remaining)
    };
    let (negative_exponent, exponent, remaining) = if matches!(remaining.first(), Some(b'e' | b'E'))
    {
        let unsigned = &remaining[1..];
        let (negative, unsigned) = if let Some(tail) = unsigned.strip_prefix(b"-") {
            (true, tail)
        } else {
            (false, unsigned.strip_prefix(b"+").unwrap_or(unsigned))
        };
        let (digits, tail) = split_digits(unsigned);
        if digits.is_empty() {
            return None;
        }
        (negative, digits, tail)
    } else {
        (false, &[][..], remaining)
    };
    number_in_range(integer, fraction, exponent, negative_exponent).then_some(remaining)
}

fn number_in_range(
    integer: &[u8],
    fraction: &[u8],
    exponent: &[u8],
    negative_exponent: bool,
) -> bool {
    let digits = integer.iter().chain(fraction).copied();
    let Some(first_nonzero) = digits.clone().position(|digit| digit != b'0') else {
        return true;
    };
    let mut power = 0_i64;
    for &digit in exponent {
        if power > 10_000 {
            return negative_exponent;
        }
        power = power * 10 + i64::from(digit - b'0');
    }
    let exponent = if negative_exponent { -power } else { power };
    let adjusted = integer.len() as i128 - first_nonzero as i128 - 1 + i128::from(exponent);
    match adjusted.cmp(&308) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Greater => false,
        std::cmp::Ordering::Equal => {
            // The stream policy compares only the first 17 significant digits.
            let limit = b"17976931348623157";
            digits
                .skip(first_nonzero)
                .take(limit.len())
                .cmp(limit.iter().copied())
                .is_le()
        }
    }
}
