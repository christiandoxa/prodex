use anyhow::{Context, Result};
use serde_json::Value;
use std::io::{self, BufRead, Read, Write};

const MCP_MESSAGE_MAX_BYTES: usize = 64 * 1024 * 1024;
// Framing headers are bounded independently so an attacker cannot grow the
// first-line buffer to the much larger JSON message limit.
const MCP_FIRST_HEADER_LINE_MAX_BYTES: usize = 4 * 1024;
const MCP_HEADER_LINE_MAX_BYTES: usize = 16 * 1024;
// Bound the complete framing block, including blank preambles and separators,
// without reducing the larger JSON message limit.
const MCP_FRAMING_METADATA_MAX_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpMessageFraming {
    JsonLine,
    ContentLength,
}

pub fn read_mcp_message<R: BufRead>(reader: &mut R) -> Result<Option<(Value, McpMessageFraming)>> {
    let mut framing_bytes = 0;
    let Some(first) = read_mcp_first_line(reader, &mut framing_bytes)? else {
        return Ok(None);
    };
    if is_content_length_header(&first) {
        let content_length = parse_content_length(&first)?;
        if content_length > MCP_MESSAGE_MAX_BYTES {
            anyhow::bail!(
                "MCP message exceeds safe size limit ({} bytes)",
                MCP_MESSAGE_MAX_BYTES
            );
        }
        while let Some((header, _)) =
            read_mcp_line(reader, McpLineLimit::Fixed(MCP_HEADER_LINE_MAX_BYTES))?
        {
            charge_mcp_framing_bytes(&mut framing_bytes, header.len())?;
            let trimmed = header.trim();
            if trimmed.is_empty() {
                break;
            }
            if is_content_length_header(trimmed) {
                anyhow::bail!("duplicate MCP Content-Length header");
            }
        }
        let mut body = Vec::new();
        reader.take(content_length as u64).read_to_end(&mut body)?;
        if body.len() != content_length {
            return Err(
                io::Error::new(io::ErrorKind::UnexpectedEof, "truncated MCP JSON body").into(),
            );
        }
        let value = serde_json::from_slice(&body).context("failed to parse MCP JSON body")?;
        return Ok(Some((value, McpMessageFraming::ContentLength)));
    }
    let value = serde_json::from_str(first.trim()).context("failed to parse MCP JSON line")?;
    Ok(Some((value, McpMessageFraming::JsonLine)))
}

fn is_content_length_header(line: &str) -> bool {
    const PREFIX: &[u8] = b"content-length:";
    line.as_bytes()
        .get(..PREFIX.len())
        .is_some_and(|name| name.eq_ignore_ascii_case(PREFIX))
}

fn is_json_start(byte: u8) -> bool {
    matches!(byte, b'{' | b'[')
}

fn read_mcp_first_line<R: BufRead>(
    reader: &mut R,
    framing_bytes: &mut usize,
) -> io::Result<Option<String>> {
    loop {
        let Some((line, first_non_whitespace)) = read_mcp_line(reader, McpLineLimit::First)? else {
            return Ok(None);
        };
        let empty = line.trim().is_empty();
        if empty || first_non_whitespace.is_some_and(|byte| !is_json_start(byte)) {
            charge_mcp_framing_bytes(framing_bytes, line.len())?;
        }
        if !empty {
            return Ok(Some(line));
        }
    }
}

fn charge_mcp_framing_bytes(total: &mut usize, bytes: usize) -> io::Result<()> {
    let next = total.saturating_add(bytes);
    if next > MCP_FRAMING_METADATA_MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "MCP framing headers exceed safe size limit ({MCP_FRAMING_METADATA_MAX_BYTES} bytes)"
            ),
        ));
    }
    *total = next;
    Ok(())
}

#[derive(Clone, Copy)]
enum McpLineLimit {
    First,
    Fixed(usize),
}

fn read_mcp_line<R: BufRead>(
    reader: &mut R,
    line_limit: McpLineLimit,
) -> io::Result<Option<(String, Option<u8>)>> {
    let mut bytes = Vec::new();
    let mut first_non_whitespace = None;
    let scan_limit = match line_limit {
        McpLineLimit::First => MCP_MESSAGE_MAX_BYTES,
        McpLineLimit::Fixed(limit) => limit,
    };
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            break;
        }
        let available = &available[..available.len().min(scan_limit.saturating_add(1))];
        let line_end = available.iter().position(|byte| *byte == b'\n');
        let take = line_end.map_or(available.len(), |index| index + 1);
        let chunk = &available[..take];
        let (limit, description) = match line_limit {
            McpLineLimit::First => {
                if first_non_whitespace.is_none() {
                    first_non_whitespace = chunk
                        .iter()
                        .copied()
                        .find(|byte| !byte.is_ascii_whitespace());
                }
                let limit = if first_non_whitespace.is_some_and(is_json_start) {
                    MCP_MESSAGE_MAX_BYTES
                } else {
                    MCP_FIRST_HEADER_LINE_MAX_BYTES
                };
                (limit, "first line")
            }
            McpLineLimit::Fixed(limit) => (limit, "line"),
        };
        if bytes.len().saturating_add(take) > limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("MCP {description} exceeds safe size limit ({limit} bytes)"),
            ));
        }
        bytes.extend_from_slice(chunk);
        reader.consume(take);
        if line_end.is_some() {
            break;
        }
    }
    String::from_utf8(bytes)
        .map(|line| Some((line, first_non_whitespace)))
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

pub fn parse_content_length(line: &str) -> Result<usize> {
    anyhow::ensure!(
        line.len() <= MCP_FRAMING_METADATA_MAX_BYTES,
        "invalid Content-Length header"
    );
    let (_, value) = line
        .split_once(':')
        .context("invalid Content-Length header")?;
    value.trim().parse().context("invalid Content-Length value")
}

pub fn write_mcp_message<W: Write>(
    writer: &mut W,
    response: &Value,
    framing: McpMessageFraming,
) -> Result<()> {
    let body = serde_json::to_vec(response).context("failed to serialize MCP response")?;
    match framing {
        McpMessageFraming::JsonLine => {
            writer.write_all(&body)?;
            writer.write_all(b"\n")?;
        }
        McpMessageFraming::ContentLength => {
            write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
            writer.write_all(&body)?;
        }
    }
    writer.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::BufReader;

    #[test]
    fn reads_json_line_message() {
        let mut reader = BufReader::new(br#"{"jsonrpc":"2.0","id":1}"#.as_slice());
        let (value, framing) = read_mcp_message(&mut reader).unwrap().unwrap();
        assert_eq!(framing, McpMessageFraming::JsonLine);
        assert_eq!(value["id"], 1);
    }

    #[test]
    fn reads_content_length_message() {
        let body = br#"{"jsonrpc":"2.0","id":1}"#;
        let raw = format!("Content-Length: {}\r\n\r\n", body.len());
        let mut bytes = raw.into_bytes();
        bytes.extend_from_slice(body);
        let mut reader = BufReader::new(bytes.as_slice());
        let (value, framing) = read_mcp_message(&mut reader).unwrap().unwrap();
        assert_eq!(framing, McpMessageFraming::ContentLength);
        assert_eq!(value["id"], 1);
    }

    #[test]
    fn rejects_oversized_content_length_without_allocating_body() {
        let raw = format!("Content-Length: {}\r\n\r\n", MCP_MESSAGE_MAX_BYTES + 1);
        let mut reader = BufReader::new(raw.as_bytes());

        let err = read_mcp_message(&mut reader).expect_err("oversized MCP frame should fail");

        assert!(err.to_string().contains("safe size limit"));
    }

    #[test]
    fn rejects_oversized_first_header_before_growing_header_buffer() {
        let raw = format!(
            "Content-Length: {}\r\n",
            "x".repeat(MCP_FIRST_HEADER_LINE_MAX_BYTES)
        );
        let mut reader = BufReader::new(raw.as_bytes());

        let err = read_mcp_message(&mut reader).expect_err("oversized header should fail");

        assert!(
            err.to_string()
                .contains("first line exceeds safe size limit")
        );
    }

    #[test]
    fn rejects_oversized_header_even_when_its_name_starts_like_a_json_literal() {
        for prefix in ["transfer-encoding: ", "false-header: ", "null-header: "] {
            let raw = format!(
                "{prefix}{}\r\n",
                "x".repeat(MCP_FIRST_HEADER_LINE_MAX_BYTES)
            );
            let mut reader = BufReader::new(raw.as_bytes());

            let err = read_mcp_message(&mut reader).expect_err("oversized header should fail");

            assert!(
                err.to_string()
                    .contains("first line exceeds safe size limit"),
                "unexpected error for {prefix:?}: {err}"
            );
        }
    }

    #[test]
    fn rejects_oversized_whitespace_prefix_before_header_classification() {
        let raw = format!(
            "{}Content-Length: 2\r\n",
            " ".repeat(MCP_FIRST_HEADER_LINE_MAX_BYTES)
        );
        let mut reader = BufReader::new(raw.as_bytes());

        let err = read_mcp_message(&mut reader).expect_err("oversized header prefix should fail");

        assert!(
            err.to_string()
                .contains("first line exceeds safe size limit")
        );
    }

    #[test]
    fn first_header_line_accepts_exact_safe_limit() {
        let raw = format!("{}\n", "x".repeat(MCP_FIRST_HEADER_LINE_MAX_BYTES - 1));
        let mut reader = BufReader::new(raw.as_bytes());
        let mut framing_bytes = 0;

        let line = read_mcp_first_line(&mut reader, &mut framing_bytes)
            .unwrap()
            .unwrap();

        assert_eq!(line.len(), MCP_FIRST_HEADER_LINE_MAX_BYTES);
    }

    #[test]
    fn framing_header_budget_bounds_repeated_continuation_headers() {
        let body = br#"{}"#;
        let continuation = "X: \r\n";
        let separator = "\r\n";
        let first = format!("Content-Length: {}\r\n", body.len());
        let continuation_count =
            (MCP_FRAMING_METADATA_MAX_BYTES - first.len() - separator.len()) / continuation.len();
        assert_eq!(
            first.len() + continuation_count * continuation.len() + separator.len(),
            MCP_FRAMING_METADATA_MAX_BYTES
        );
        let frame = |count| {
            let mut bytes = first.as_bytes().to_vec();
            bytes.extend_from_slice(continuation.repeat(count).as_bytes());
            bytes.extend_from_slice(separator.as_bytes());
            bytes.extend_from_slice(body);
            bytes
        };

        let exact = frame(continuation_count);
        let mut reader = BufReader::new(exact.as_slice());
        let (value, framing_type) = read_mcp_message(&mut reader)
            .expect("exact framing metadata budget should be accepted")
            .expect("message should be present");
        assert_eq!(framing_type, McpMessageFraming::ContentLength);
        assert_eq!(value, json!({}));

        let over = frame(continuation_count + 1);
        let mut reader = BufReader::new(over.as_slice());
        let err = read_mcp_message(&mut reader).expect_err("metadata over budget should fail");
        assert!(err.to_string().contains("framing headers"));
    }

    #[test]
    fn framing_header_budget_bounds_repeated_blank_preamble() {
        let body = br#"{"jsonrpc":"2.0","id":1}"#;
        let mut exact = vec![b'\n'; MCP_FRAMING_METADATA_MAX_BYTES];
        exact.extend_from_slice(body);
        exact.push(b'\n');
        let mut reader = BufReader::new(exact.as_slice());
        let (value, framing) = read_mcp_message(&mut reader)
            .expect("exact preamble budget should be accepted")
            .expect("message should be present");
        assert_eq!(framing, McpMessageFraming::JsonLine);
        assert_eq!(value["id"], 1);

        let mut over = vec![b'\n'; MCP_FRAMING_METADATA_MAX_BYTES + 1];
        over.extend_from_slice(body);
        let mut reader = BufReader::new(over.as_slice());
        let err = read_mcp_message(&mut reader).expect_err("preamble over budget should fail");
        assert!(err.to_string().contains("framing headers"));
    }

    #[test]
    fn large_json_line_keeps_message_limit_after_first_line_classification() {
        let payload_bytes = MCP_FRAMING_METADATA_MAX_BYTES + 1;
        let body = serde_json::to_string(&json!({"payload": "x".repeat(payload_bytes)})).unwrap();
        let mut reader = BufReader::new(body.as_bytes());

        let (value, framing) = read_mcp_message(&mut reader).unwrap().unwrap();

        assert_eq!(framing, McpMessageFraming::JsonLine);
        assert_eq!(value["payload"].as_str().unwrap().len(), payload_bytes);
    }

    #[test]
    fn first_line_keeps_raw_classification_across_buffer_fills() {
        let mut reader = BufReader::with_capacity(3, b" \t\r {\"a\":1}\nnext\n".as_slice());
        assert_eq!(
            read_mcp_line(&mut reader, McpLineLimit::First).unwrap(),
            Some((" \t\r {\"a\":1}\n".into(), Some(b'{')))
        );
        assert_eq!(
            read_mcp_line(&mut reader, McpLineLimit::First).unwrap(),
            Some(("next\n".into(), Some(b'n')))
        );
        let mut reader = BufReader::with_capacity(1, b"\x0b{\n".as_slice());
        assert_eq!(
            read_mcp_line(&mut reader, McpLineLimit::First).unwrap(),
            Some(("\x0b{\n".into(), Some(b'\x0b')))
        );
    }

    #[test]
    fn content_length_parser_preserves_decimal_syntax_and_header_budget() {
        assert_eq!(
            parse_content_length("Content-Length: \u{3000}+01\r\n").unwrap(),
            1
        );
        assert!(
            parse_content_length("Content-Length 1")
                .unwrap_err()
                .to_string()
                .contains("invalid Content-Length header")
        );
        for value in ["1_0", "-1", "+", "18446744073709551616"] {
            assert!(
                parse_content_length(&format!("Content-Length: {value}"))
                    .unwrap_err()
                    .to_string()
                    .contains("invalid Content-Length value")
            );
        }
        let oversized = format!(
            "Content-Length: {}0",
            " ".repeat(MCP_FRAMING_METADATA_MAX_BYTES)
        );
        assert!(
            parse_content_length(&oversized)
                .unwrap_err()
                .to_string()
                .contains("invalid Content-Length header")
        );
    }

    #[test]
    fn rejects_invalid_utf8_after_first_line_classification() {
        let mut reader = BufReader::new(&[b'{', 0xff, b'\n'][..]);

        let err = read_mcp_message(&mut reader).expect_err("invalid UTF-8 should fail closed");

        assert_eq!(
            err.downcast_ref::<std::io::Error>()
                .map(std::io::Error::kind),
            Some(std::io::ErrorKind::InvalidData)
        );
    }

    #[test]
    fn rejects_maximum_declared_content_length_without_body_allocation() {
        let raw = format!("Content-Length: {}\r\n\r\n", usize::MAX);
        let mut reader = BufReader::new(raw.as_bytes());

        let err = read_mcp_message(&mut reader).expect_err("malicious declared size should fail");

        assert!(err.to_string().contains("safe size limit"));
    }

    #[test]
    fn rejects_truncated_content_length_frame() {
        struct SmallReads<'a>(&'a [u8]);

        impl Read for SmallReads<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                assert!(
                    buffer.len() <= 4096,
                    "a short read should not reserve the advertised body"
                );
                self.0.read(buffer)
            }
        }

        let raw = format!("Content-Length: {MCP_MESSAGE_MAX_BYTES}\r\n\r\n{{}}");
        let mut reader = BufReader::with_capacity(128, SmallReads(raw.as_bytes()));

        let err = read_mcp_message(&mut reader).expect_err("truncated MCP frame should fail");

        assert_eq!(
            err.downcast_ref::<std::io::Error>()
                .map(std::io::Error::kind),
            Some(std::io::ErrorKind::UnexpectedEof)
        );
    }

    #[test]
    fn rejects_duplicate_content_length_header() {
        let mut reader =
            BufReader::new(b"Content-Length: 1\r\n  CONTENT-LENGTH: 2\r\n\r\n{}".as_slice());

        let err = read_mcp_message(&mut reader).expect_err("ambiguous MCP frame should fail");

        assert!(err.to_string().contains("duplicate MCP Content-Length"));
    }

    #[test]
    fn limited_line_reader_rejects_oversized_json_line() {
        let mut reader = BufReader::new(b"12345\n".as_slice());

        let err = read_mcp_line(&mut reader, McpLineLimit::Fixed(4))
            .expect_err("oversized line should fail");

        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn limited_line_reader_accepts_exact_limit() {
        let mut reader = BufReader::new(b"1234\n".as_slice());

        assert_eq!(
            read_mcp_line(&mut reader, McpLineLimit::Fixed(5)).unwrap(),
            Some(("1234\n".into(), None))
        );
    }

    #[test]
    fn writes_framed_messages() {
        let response = json!({"jsonrpc":"2.0","id":1,"result":{}});
        let mut json_line = Vec::new();
        write_mcp_message(&mut json_line, &response, McpMessageFraming::JsonLine).unwrap();
        assert_eq!(json_line.last(), Some(&b'\n'));

        let mut content_length = Vec::new();
        write_mcp_message(
            &mut content_length,
            &response,
            McpMessageFraming::ContentLength,
        )
        .unwrap();
        assert!(content_length.starts_with(b"Content-Length:"));
    }
}
