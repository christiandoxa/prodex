//! Bounded JSON argument syntax for provider adapters.

pub(crate) use super::consume_unicode_unit;
use super::{scan_string, skip_whitespace};

#[derive(Clone, Copy)]
pub(crate) struct JsonArgumentSyntax {
    max_value_depth: usize,
    max_container_depth: usize,
    strict_escapes: bool,
    decode_limits: bool,
}

// OpenAI's command adapter checks lexical shape and preserves the source text.
#[cfg(feature = "mojo-runtime")]
pub(crate) const OPENAI_ARGUMENTS: JsonArgumentSyntax = JsonArgumentSyntax {
    max_value_depth: 128,
    max_container_depth: 128,
    strict_escapes: true,
    decode_limits: false,
};

// DeepSeek's final stream arguments additionally match decoded JSON limits.
#[cfg(feature = "mojo-rich")]
pub(crate) const DEEPSEEK_ARGUMENTS: JsonArgumentSyntax = JsonArgumentSyntax {
    max_value_depth: 127,
    max_container_depth: 126,
    strict_escapes: true,
    decode_limits: true,
};

// Gemini validates primitive syntax and retains the structural string grammar
// inside JSON fragments decoded from tool-call arguments and tool responses.
#[cfg(feature = "mojo-provider-constraints")]
pub(crate) const GEMINI_ARGUMENTS: JsonArgumentSyntax = JsonArgumentSyntax {
    max_value_depth: super::MAX_DEPTH,
    max_container_depth: super::MAX_DEPTH,
    strict_escapes: false,
    decode_limits: false,
};

impl JsonArgumentSyntax {
    pub(crate) fn consume_value(self, input: &[u8], depth: usize) -> Option<&[u8]> {
        if depth > self.max_value_depth {
            return None;
        }
        let input = skip_whitespace(input);
        match *input.first()? {
            b'"' => self.consume_string(input),
            b't' => input.strip_prefix(b"true"),
            b'f' => input.strip_prefix(b"false"),
            b'n' => input.strip_prefix(b"null"),
            b'[' | b'{' if depth <= self.max_container_depth => {
                self.consume_container(input, depth)
            }
            b'[' | b'{' => None,
            _ => self.consume_number(input),
        }
    }

    fn consume_container(self, input: &[u8], depth: usize) -> Option<&[u8]> {
        let (&opening, tail) = input.split_first()?;
        let object = opening == b'{';
        let closing = if object { b'}' } else { b']' };
        let mut remaining = skip_whitespace(tail);
        if let Some(tail) = remaining.strip_prefix(&[closing]) {
            return Some(tail);
        }
        loop {
            if object {
                remaining = skip_whitespace(self.consume_string(remaining)?).strip_prefix(b":")?;
            }
            remaining = skip_whitespace(self.consume_value(remaining, depth + 1)?);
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

    pub(crate) fn consume_string(self, input: &[u8]) -> Option<&[u8]> {
        if !self.strict_escapes {
            return scan_string(input);
        }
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
                        b'u' => {
                            let (unit, tail) = consume_unicode_unit(tail)?;
                            if self.decode_limits {
                                validate_surrogates(unit, tail)?
                            } else {
                                tail
                            }
                        }
                        _ => return None,
                    };
                }
                _ => {}
            }
        }
        None
    }

    fn consume_number(self, input: &[u8]) -> Option<&[u8]> {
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
        let (negative_exponent, exponent, remaining) =
            if matches!(remaining.first(), Some(b'e' | b'E')) {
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
        (!self.decode_limits || number_in_range(integer, fraction, exponent, negative_exponent))
            .then_some(remaining)
    }
}

fn validate_surrogates(unit: u16, tail: &[u8]) -> Option<&[u8]> {
    match unit {
        0xd800..=0xdbff => {
            let (low_surrogate, tail) = consume_unicode_unit(tail.strip_prefix(b"\\u")?)?;
            (0xdc00..=0xdfff).contains(&low_surrogate).then_some(tail)
        }
        0xdc00..=0xdfff => None,
        _ => Some(tail),
    }
}

fn split_digits(input: &[u8]) -> (&[u8], &[u8]) {
    let end = input
        .iter()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(input.len());
    input.split_at(end)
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
