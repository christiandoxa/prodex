/// Timestamp and message borrowed from a plain-text log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlainLogEnvelope<'a> {
    pub timestamp: Option<&'a str>,
    pub message: &'a str,
}

pub fn parse_plain_log_envelope(line: &str) -> PlainLogEnvelope<'_> {
    let Some((prefix, message)) = line.split_once("] ") else {
        return PlainLogEnvelope {
            timestamp: None,
            message: line,
        };
    };
    PlainLogEnvelope {
        timestamp: prefix.strip_prefix('['),
        message,
    }
}

/// Skip the first partial line of a tail when it ends with a newline.
pub fn log_tail_boundary(buffer: &[u8], read_started_mid_file: bool) -> usize {
    if !read_started_mid_file {
        return 0;
    }
    buffer
        .iter()
        .position(|&byte| byte == b'\n')
        .map_or(0, |index| index + 1)
}

pub(super) enum LogToken<'a> {
    Word(&'a str),
    Field { key: &'a str, value: &'a str },
}

pub(super) struct LogTokens<'a, const VERTICAL_TAB_IS_SPACE: bool> {
    remaining: &'a str,
}

impl<'a> LogTokens<'a, false> {
    pub(super) fn new(message: &'a str) -> Self {
        Self { remaining: message }
    }
}

impl<'a> LogTokens<'a, true> {
    pub(super) fn diagnostic(message: &'a str) -> Self {
        Self { remaining: message }
    }
}

impl<'a, const VERTICAL_TAB_IS_SPACE: bool> LogTokens<'a, VERTICAL_TAB_IS_SPACE> {
    pub(super) fn first_word(mut self) -> Option<&'a str> {
        self.find_map(|token| match token {
            LogToken::Word(word) => Some(word),
            LogToken::Field { .. } => None,
        })
    }

    fn is_whitespace(byte: u8) -> bool {
        byte.is_ascii_whitespace() || (VERTICAL_TAB_IS_SPACE && byte == b'\x0b')
    }

    fn field_value_end(value: &str) -> usize {
        if !value.starts_with('"') {
            return value
                .bytes()
                .position(Self::is_whitespace)
                .unwrap_or(value.len());
        }

        let mut escaped = false;
        for (index, byte) in value.bytes().enumerate().skip(1) {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                return index + 1;
            }
        }
        value.len()
    }
}

impl<'a, const VERTICAL_TAB_IS_SPACE: bool> Iterator for LogTokens<'a, VERTICAL_TAB_IS_SPACE> {
    type Item = LogToken<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let input = if VERTICAL_TAB_IS_SPACE {
                let start = self
                    .remaining
                    .bytes()
                    .position(|byte| !Self::is_whitespace(byte))?;
                &self.remaining[start..]
            } else {
                self.remaining.trim_ascii_start()
            };
            if input.is_empty() {
                return None;
            }
            // ASCII delimiters are also UTF-8 codepoint boundaries.
            let token_end = input
                .bytes()
                .position(|byte| Self::is_whitespace(byte) || byte == b'=')
                .unwrap_or(input.len());
            let (token, suffix) = input.split_at(token_end);
            let Some(value) = suffix.strip_prefix('=') else {
                self.remaining = suffix;
                return Some(LogToken::Word(token));
            };

            let (value, rest) = value.split_at(Self::field_value_end(value));
            self.remaining = rest;
            if !token.is_empty() && !value.is_empty() {
                return Some(LogToken::Field { key: token, value });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_log_envelope_uses_the_first_delimiter_and_preserves_utf8() {
        for (line, timestamp, message) in [
            (
                "[2026-10-14T10:00:00Z] ✅ ready",
                Some("2026-10-14T10:00:00Z"),
                "✅ ready",
            ),
            ("[x]  next] later", Some("x"), " next] later"),
            ("prefix] hello", None, "hello"),
            ("[unterminated", None, "[unterminated"),
            ("[] ", Some(""), ""),
            ("[ ] ", Some(" "), ""),
            ("", None, ""),
            ("🙂 ] message", None, "message"),
        ] {
            assert_eq!(
                parse_plain_log_envelope(line),
                PlainLogEnvelope { timestamp, message },
                "{line:?}",
            );
        }
    }

    #[test]
    fn log_tail_boundary_handles_partial_lines_and_non_utf8_bytes() {
        for (source, partial, expected) in [
            (b"complete\nnext\n".as_slice(), false, 0),
            (b"complete\nnext\n".as_slice(), true, 9),
            (b"part\r\nnext".as_slice(), true, 6),
            (b"no-newline".as_slice(), true, 0),
            (b"\nnext".as_slice(), true, 1),
            (b"".as_slice(), true, 0),
            (b"\xff\xfex\nrest".as_slice(), true, 4),
        ] {
            assert_eq!(log_tail_boundary(source, partial), expected);
        }
    }
}
