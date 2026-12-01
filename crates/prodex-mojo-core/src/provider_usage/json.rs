use super::ProviderUsagePlan;
use crate::MojoError;

const MAX_DEPTH: usize = 256;

pub fn extract_json(source: &str) -> Result<ProviderUsagePlan, MojoError> {
    let root = skip_whitespace(source.as_bytes());
    let rest = scan_value(root, 0).ok_or(MojoError::InvalidInput)?;
    if !skip_whitespace(rest).is_empty() {
        return Err(MojoError::InvalidInput);
    }
    let root = &root[..root.len() - rest.len()];
    let usage = member(root, b"usage")
        .or_else(|| member(root, b"response").and_then(|response| member(response, b"usage")))
        .or_else(|| member(root, b"message").and_then(|message| member(message, b"usage")))
        .unwrap_or(root);
    let metadata = member(root, b"usageMetadata");
    let count = |names: &[&[u8]], metadata_name: &[u8]| {
        names
            .iter()
            .find_map(|name| unsigned_member(usage, name))
            .or_else(|| metadata.and_then(|value| unsigned_member(value, metadata_name)))
    };
    Ok(ProviderUsagePlan {
        input_tokens: count(
            &[
                b"input_tokens",
                b"prompt_tokens",
                b"promptTokens",
                b"inputTokens",
                b"cache_creation_input_tokens",
            ],
            b"promptTokenCount",
        ),
        output_tokens: count(
            &[
                b"output_tokens",
                b"completion_tokens",
                b"completionTokens",
                b"outputTokens",
            ],
            b"candidatesTokenCount",
        ),
        total_tokens: count(&[b"total_tokens", b"totalTokens"], b"totalTokenCount"),
    })
}

fn unsigned_member(object: &[u8], key: &[u8]) -> Option<u64> {
    let value = member(object, key)?;
    if !value.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(value).ok()?.parse().ok()
}

fn is_json_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

fn skip_whitespace(bytes: &[u8]) -> &[u8] {
    let end = bytes
        .iter()
        .position(|&byte| !is_json_whitespace(byte))
        .unwrap_or(bytes.len());
    &bytes[end..]
}

fn scan_string(bytes: &[u8]) -> Option<&[u8]> {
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
fn scan_value(bytes: &[u8], depth: usize) -> Option<&[u8]> {
    if depth > MAX_DEPTH {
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
        rest = skip_whitespace(scan_value(rest, depth + 1)?);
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

fn member<'a>(object: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let mut rest = skip_whitespace(object.strip_prefix(b"{")?.strip_suffix(b"}")?);
    let mut selected = None;
    while !rest.is_empty() {
        let after_key = scan_string(rest)?;
        let name = &rest[1..rest.len() - after_key.len() - 1];
        let value = skip_whitespace(skip_whitespace(after_key).strip_prefix(b":")?);
        let tail = scan_value(value, 0)?;
        if name == key {
            // An exact raw key can appear more than once. The last wins.
            selected = Some(&value[..value.len() - tail.len()]);
        }
        let tail = skip_whitespace(tail);
        if tail.is_empty() {
            break;
        }
        rest = skip_whitespace(tail.strip_prefix(b",")?);
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_aliases_preserve_exact_raw_keys_and_duplicate_precedence() {
        let source = r#"{"usage":{"input_tokens":5,"input_tokens":-1,"prompt_tokens":7,
            "o\u0075tput_tokens":99,"totalTokens":10},
            "response":{"usage":{"input_tokens":500}},
            "usageMetadata":{"promptTokenCount":8,"candidatesTokenCount":4,"totalTokenCount":11}}"#;
        assert_eq!(
            extract_json(source),
            Ok(ProviderUsagePlan {
                input_tokens: Some(7),
                output_tokens: Some(4),
                total_tokens: Some(10),
            })
        );
    }

    #[test]
    fn usage_scanner_checks_nesting_and_trailing_data() {
        for (depth, expected) in [
            (MAX_DEPTH, Ok(ProviderUsagePlan::default())),
            (MAX_DEPTH + 1, Err(MojoError::InvalidInput)),
        ] {
            let source = format!("{}null{}", "[".repeat(depth), "]".repeat(depth));
            assert_eq!(extract_json(&source), expected);
        }
        assert_eq!(extract_json("{} {}"), Err(MojoError::InvalidInput));
        assert_eq!(extract_json("[1,]"), Err(MojoError::InvalidInput));
    }
}
