use crate::MojoError;
use crate::json_scan::{scan_string, scan_value, skip_whitespace, strict::consume_unicode_unit};

const OBJECT_KEYS: [&str; 6] = [
    r#""text""#,
    r#""output""#,
    r#""input""#,
    r#""query""#,
    r#""command""#,
    r#""commands""#,
];

fn skip_space(text: &str) -> &str {
    &text[text.len() - skip_whitespace(text.as_bytes()).len()..]
}

fn split_value(text: &str, depth: usize) -> Option<(&str, &str)> {
    let tail = scan_value(text.as_bytes(), depth)?;
    Some(text.split_at(text.len() - tail.len()))
}

fn items(container: &str, depth: usize) -> impl Iterator<Item = (Option<&str>, &str)> {
    let object = container.starts_with('{');
    let mut rest = skip_space(&container[1..container.len() - 1]);
    std::iter::from_fn(move || {
        let key = if object {
            let tail = scan_string(rest.as_bytes())?;
            let (key, after_key) = rest.split_at(rest.len() - tail.len());
            rest = skip_space(skip_space(after_key).strip_prefix(':')?);
            Some(key)
        } else {
            None
        };
        let (value, after_value) = split_value(rest, depth)?;
        rest = skip_space(after_value)
            .strip_prefix(',')
            .map_or("", skip_space);
        Some((key, value))
    })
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

fn escaped_char(tail: &[u8]) -> Option<(char, &[u8])> {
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

fn append_string(value: &str, output: &mut String) -> Result<bool, MojoError> {
    let start = output.len();
    let mut rest = &value[1..value.len() - 1];
    output
        .try_reserve(rest.len())
        .map_err(|_| MojoError::Capacity)?;
    while let Some((plain, escaped)) = rest.split_once('\\') {
        output.push_str(plain);
        // A selected string can fail decoding after the structural scan succeeds.
        let (decoded, tail) = escaped_char(escaped.as_bytes()).ok_or(MojoError::Capacity)?;
        output.push(decoded);
        rest = &escaped[escaped.len() - tail.len()..];
    }
    output.push_str(rest);
    Ok(!output[start..].trim().is_empty())
}

fn append_value(value: &str, depth: usize, output: &mut String) -> Result<bool, MojoError> {
    match value.as_bytes()[0] {
        b'"' => return append_string(value, output),
        b'{' | b'[' => {}
        _ if value == "null" => return Ok(false),
        _ => {
            output
                .try_reserve(value.len())
                .map_err(|_| MojoError::Capacity)?;
            output.push_str(value);
            return Ok(true);
        }
    }

    let mut preferred = [None; OBJECT_KEYS.len()];
    if let Some(body) = value.strip_prefix('{') {
        if value == "{}" {
            return Ok(false);
        }
        // The legacy compact extractor only accepts an empty object as "{}".
        if skip_space(body) == "}" {
            return Err(MojoError::Capacity);
        }
        for (key, member) in items(value, depth + 1) {
            if let Some(index) = OBJECT_KEYS.iter().position(|&name| key == Some(name)) {
                preferred[index] = Some(member);
            }
        }
        for member in preferred.into_iter().flatten() {
            let before = output.len();
            if append_value(member, depth + 1, output)? {
                return Ok(true);
            }
            output.truncate(before);
        }
    }

    let mut found = false;
    for (_, child) in items(value, depth + 1) {
        // Preferred members reached here only when their text was empty.
        if preferred
            .iter()
            .flatten()
            .any(|&member| std::ptr::eq(member, child))
        {
            continue;
        }
        let before = output.len();
        if found {
            output.try_reserve(1).map_err(|_| MojoError::Capacity)?;
            output.push('\n');
        }
        if append_value(child, depth + 1, output)? {
            found = true;
        } else {
            output.truncate(before);
        }
    }
    Ok(found)
}

/// Extracts the compact text represented by one serialized JSON value.
pub fn extract_gemini_compact_text(raw: &str) -> Result<Option<String>, MojoError> {
    let (value, tail) = split_value(skip_space(raw), 0).ok_or(MojoError::InvalidInput)?;
    if !skip_space(tail).is_empty() {
        return Err(MojoError::InvalidInput);
    }
    let mut output = String::new();
    let emitted = append_value(value, 0, &mut output)?;
    Ok((emitted || value.starts_with('"')).then_some(output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extraction_decodes_nested_json() {
        assert_eq!(
            extract_gemini_compact_text(r#"{"content":[{"text":"hello"}]}"#).unwrap(),
            Some("hello".to_string())
        );
        assert_eq!(
            extract_gemini_compact_text(r#"{"wrapper":{"query":"nested"}}"#).unwrap(),
            Some("nested".to_string())
        );
        assert_eq!(
            extract_gemini_compact_text(r#"{"query":"first","text":"second"}"#).unwrap(),
            Some("second".to_string())
        );
        assert_eq!(
            extract_gemini_compact_text(r#"["a",{"output":"b"},true]"#).unwrap(),
            Some("a\nb\ntrue".to_string())
        );
        assert_eq!(
            extract_gemini_compact_text(r#"{"text":"\u6708\nnext"}"#).unwrap(),
            Some("月\nnext".to_string())
        );
        assert_eq!(
            extract_gemini_compact_text(r#"{"text":"  "}"#).unwrap(),
            None
        );
        assert_eq!(extract_gemini_compact_text("null").unwrap(), None);
    }

    #[test]
    fn extraction_preserves_blank_root_and_selected_member_semantics() {
        assert_eq!(
            extract_gemini_compact_text(r#""""#),
            Ok(Some(String::new()))
        );
        assert_eq!(
            extract_gemini_compact_text(r#"{"text":"earlier","text":"","query":"fallback"}"#),
            Ok(Some("fallback".to_string()))
        );
        assert_eq!(
            extract_gemini_compact_text(r#"{"text":"retained","other":"\ud800"}"#),
            Ok(Some("retained".to_string()))
        );
        assert_eq!(
            extract_gemini_compact_text(r#"{"text":"\ud800"}"#),
            Err(MojoError::Capacity)
        );
        assert_eq!(extract_gemini_compact_text("{ }"), Err(MojoError::Capacity));
        assert_eq!(
            extract_gemini_compact_text("[1,]"),
            Err(MojoError::InvalidInput)
        );
    }
}
