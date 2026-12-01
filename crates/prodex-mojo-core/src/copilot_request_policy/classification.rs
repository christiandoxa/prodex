use crate::MojoError;
use crate::json_scan::{
    consume_unicode_unit, escaped_char,
    raw::{array_entries, object_members, string_body},
    root_value_span,
};

#[derive(Clone, Copy)]
pub(super) enum Matching {
    Exact,
    AsciiFolded,
}

pub(super) fn root(body: &[u8]) -> Result<&str, MojoError> {
    let text = std::str::from_utf8(body).map_err(|_| MojoError::InvalidInput)?;
    Ok(&text[root_value_span(body).ok_or(MojoError::InvalidInput)?])
}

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

fn next_codepoint(input: &[u8]) -> Option<(u32, &[u8])> {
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

fn decoded_equals(mut text: &[u8], literal: &[u8], matching: Matching) -> bool {
    for &expected in literal {
        let Some((actual, tail)) = next_codepoint(text) else {
            return false;
        };
        if actual > 127 {
            return false;
        }
        let actual = actual as u8;
        if !match matching {
            Matching::Exact => actual == expected,
            Matching::AsciiFolded => actual.eq_ignore_ascii_case(&expected),
        } {
            return false;
        }
        text = tail;
    }
    text.is_empty()
}

pub(super) fn string_equals(token: Option<&str>, literal: &[u8], matching: Matching) -> bool {
    token
        .and_then(string_body)
        .is_some_and(|text| decoded_equals(text.as_bytes(), literal, matching))
}

pub(super) fn object_member<'a>(object: &'a str, name: &[u8]) -> Option<&'a str> {
    let mut selected = None;
    for member in object_members(object, 0).ok()? {
        let (key, value) = member.ok()?;
        if string_equals(Some(key), name, Matching::Exact) {
            selected = Some(value);
        }
    }
    selected
}

fn trimmed_inner(token: &str) -> Option<&[u8]> {
    let input = string_body(token)?.as_bytes();
    let mut text = input;
    let mut start = None;
    let mut end = 0;
    while !text.is_empty() {
        let (value, tail) = next_codepoint(text)?;
        let whitespace =
            matches!(value, 28..=31) || char::from_u32(value).is_some_and(char::is_whitespace);
        if !whitespace {
            start.get_or_insert(input.len() - text.len());
            end = input.len() - tail.len();
        }
        text = tail;
    }
    Some(&input[start?..end])
}

fn any_entry(array: Option<&str>, mut predicate: impl FnMut(&str) -> bool) -> bool {
    let Some(mut entries) = array.and_then(|array| array_entries(array, 0).ok()) else {
        return false;
    };
    entries.any(|entry| entry.is_ok_and(&mut predicate))
}

pub fn has_agent_input(body: &[u8]) -> Result<bool, MojoError> {
    let request = root(body)?;
    let chat = any_entry(object_member(request, b"messages"), |message| {
        let role = object_member(message, b"role");
        string_equals(role, b"assistant", Matching::AsciiFolded)
            || string_equals(role, b"tool", Matching::AsciiFolded)
    });
    Ok(chat
        || any_entry(object_member(request, b"input"), |item| {
            item.starts_with('{')
                && object_member(item, b"role")
                    .and_then(trimmed_inner)
                    .is_none_or(|role| decoded_equals(role, b"assistant", Matching::AsciiFolded))
        }))
}

fn responses_image(item: &str) -> bool {
    string_equals(
        object_member(item, b"type"),
        b"input_image",
        Matching::Exact,
    ) && [b"image_url".as_slice(), b"file_id"]
        .into_iter()
        .any(|key| object_member(item, key).and_then(trimmed_inner).is_some())
}

pub fn has_vision_input(body: &[u8]) -> Result<bool, MojoError> {
    let request = root(body)?;
    let responses = any_entry(object_member(request, b"input"), |item| {
        responses_image(item)
            || (string_equals(object_member(item, b"type"), b"message", Matching::Exact)
                && any_entry(object_member(item, b"content"), responses_image))
    });
    Ok(responses
        || any_entry(object_member(request, b"messages"), |message| {
            string_equals(object_member(message, b"role"), b"user", Matching::Exact)
                && any_entry(object_member(message, b"content"), |content| {
                    string_equals(
                        object_member(content, b"type"),
                        b"image_url",
                        Matching::Exact,
                    ) && object_member(content, b"image_url")
                        .and_then(|image| object_member(image, b"url"))
                        .and_then(trimmed_inner)
                        .is_some()
                })
        }))
}

pub fn response_id(body: &[u8]) -> Result<Option<String>, MojoError> {
    let response = root(body)?;
    let token = object_member(response, b"response")
        .and_then(|response| object_member(response, b"id"))
        .and_then(string_body)
        .or_else(|| object_member(response, b"id").and_then(string_body))
        .or_else(|| object_member(response, b"response_id").and_then(string_body));
    let Some(token) = token else {
        return Ok(None);
    };
    let mut decoded = String::new();
    let token = if token.contains('\\') {
        let mut text = token;
        while let Some((prefix, escaped)) = text.split_once('\\') {
            decoded.push_str(prefix);
            let (ch, tail) = escaped_char(escaped.as_bytes()).ok_or(MojoError::InvalidInput)?;
            decoded.push(ch);
            text = &escaped[escaped.len() - tail.len()..];
        }
        decoded.push_str(text);
        decoded.as_str()
    } else {
        token
    };
    let id = token.trim();
    Ok((!id.is_empty()).then(|| id.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copilot_decodes_keys_and_keeps_distinct_classifier_and_response_id_rules() {
        assert_eq!(
            has_agent_input(br#"{"messages":[{"role":"user","\u0072ole":"\assistant"}]}"#),
            Ok(true)
        );
        assert_eq!(
            has_agent_input(br#"{"input":[{"role":"\u001cASSISTANT\u001f"}]}"#),
            Ok(true)
        );
        assert_eq!(
            response_id(br#"{"response":{"id":"\q"},"id":"fallback"}"#),
            Err(MojoError::InvalidInput)
        );
        assert_eq!(
            response_id(br#"{"response":{"id":"  "},"id":"fallback"}"#),
            Ok(None)
        );
        assert_eq!(
            response_id(br#"{"id":"ignored","\u0069d":" \uD83E\uDDED "}"#),
            Ok(Some("🧭".to_owned()))
        );
    }
}
