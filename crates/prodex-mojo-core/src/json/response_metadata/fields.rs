use crate::MojoError;
use crate::json_scan::MAX_DEPTH;
use crate::json_scan::raw::{array_entries, last_member, object_members, string_body};
use crate::json_scan::strict::consume_unicode_unit;

const TURN_STATE_HEADER: &str = "x-codex-turn-state";
const USAGE_SCAN_LIMIT: usize = 2_048;

fn unicode_escape(tail: &[u8]) -> Option<(char, &[u8])> {
    let (unit, tail) = consume_unicode_unit(tail)?;
    let (codepoint, tail) = if (0xd800..=0xdbff).contains(&unit) {
        let (low, tail) = consume_unicode_unit(tail.strip_prefix(b"\\u")?)?;
        if !(0xdc00..=0xdfff).contains(&low) {
            return None;
        }
        (
            0x1_0000 + (u32::from(unit - 0xd800) << 10) + u32::from(low - 0xdc00),
            tail,
        )
    } else {
        (u32::from(unit), tail)
    };
    Some((char::from_u32(codepoint)?, tail))
}

fn escaped_char(text: &str) -> Option<(char, &str)> {
    let (&escape, tail) = text.as_bytes().split_first()?;
    let (ch, tail) = match escape {
        b'u' => unicode_escape(tail)?,
        b'b' => ('\x08', tail),
        b'f' => ('\x0c', tail),
        b'n' => ('\n', tail),
        b'r' => ('\r', tail),
        b't' => ('\t', tail),
        b'"' | b'\\' | b'/' => (char::from(escape), tail),
        _ => return None,
    };
    Some((ch, &text[text.len() - tail.len()..]))
}

pub(super) fn nonblank(token: &&str) -> bool {
    let Some(mut text) = string_body(token) else {
        return false;
    };
    while let Some(ch) = text.chars().next() {
        let tail = &text[ch.len_utf8()..];
        let (decoded, tail) = if ch == '\\' {
            let Some(decoded) = escaped_char(tail) else {
                return false;
            };
            decoded
        } else {
            (ch, tail)
        };
        if !decoded.is_whitespace() {
            return true;
        }
        text = tail;
    }
    false
}

fn header_value(value: &str, depth: usize) -> Option<&str> {
    if depth > MAX_DEPTH {
        return None;
    }
    if nonblank(&value) {
        return Some(value);
    }
    for entry in array_entries(value, depth + 1).ok()? {
        if let Some(found) = header_value(entry.ok()?, depth + 1) {
            return Some(found);
        }
    }
    None
}

fn is_turn_state(token: &str) -> bool {
    string_body(token).is_some_and(|name| name.eq_ignore_ascii_case(TURN_STATE_HEADER))
}

fn header_entry(entry: &str) -> Option<(&str, &str)> {
    if entry.starts_with('[') {
        let mut pair = array_entries(entry, 0).ok()?;
        return Some((pair.next()?.ok()?, pair.next()?.ok()?));
    }
    let name = last_member(entry, "name").or_else(|| last_member(entry, "key"))?;
    let value = last_member(entry, "value").or_else(|| last_member(entry, "values"))?;
    Some((name, value))
}

pub(super) fn headers_state(headers: &str) -> Option<&str> {
    if headers.starts_with('{') {
        for member in object_members(headers, 0).ok()? {
            let (name, value) = member.ok()?;
            if is_turn_state(name)
                && let Some(found) = header_value(value, 0)
            {
                return Some(found);
            }
        }
    } else {
        for entry in array_entries(headers, 0).ok()? {
            let Some((name, value)) = header_entry(entry.ok()?) else {
                continue;
            };
            if is_turn_state(name)
                && let Some(found) = header_value(value, 0)
            {
                return Some(found);
            }
        }
    }
    None
}

type Usage<'a> = [Option<&'a str>; 4];

fn number_field<'a>(object: &'a str, key: &str) -> Option<&'a str> {
    last_member(object, key).filter(|value| {
        *value == "-0"
            || (value.len() <= 20
                && value.bytes().all(|byte| byte.is_ascii_digit())
                && value.parse::<u64>().is_ok())
    })
}

fn nested_number<'a>(object: &'a str, key: &str, field: &str) -> Option<&'a str> {
    number_field(last_member(object, key)?, field)
}

fn usage(value: &str) -> Option<Usage<'_>> {
    let input =
        number_field(value, "input_tokens").or_else(|| number_field(value, "prompt_tokens"));
    let cached = number_field(value, "cached_input_tokens")
        .or_else(|| nested_number(value, "input_tokens_details", "cached_tokens"))
        .or_else(|| nested_number(value, "input_tokens_details", "cached_input_tokens"))
        .or_else(|| nested_number(value, "prompt_tokens_details", "cached_tokens"));
    let output =
        number_field(value, "output_tokens").or_else(|| number_field(value, "completion_tokens"));
    let reasoning = number_field(value, "reasoning_tokens")
        .or_else(|| nested_number(value, "output_tokens_details", "reasoning_tokens"))
        .or_else(|| nested_number(value, "completion_tokens_details", "reasoning_tokens"));
    let fields = [input, cached, output, reasoning];
    fields.iter().any(Option::is_some).then_some(fields)
}

fn scan_children<'a>(
    children: impl Iterator<Item = Result<&'a str, MojoError>>,
    remaining: &mut usize,
    depth: usize,
) -> Option<Usage<'a>> {
    for child in children {
        if let Some(found) = scan(child.ok()?, remaining, depth) {
            return Some(found);
        }
        if *remaining == 0 {
            break;
        }
    }
    None
}

fn scan<'a>(value: &'a str, remaining: &mut usize, depth: usize) -> Option<Usage<'a>> {
    if depth > MAX_DEPTH || *remaining == 0 {
        return None;
    }
    *remaining -= 1;
    match value.as_bytes().first() {
        Some(b'{') => {
            if let Some(found) = last_member(value, "usage")
                .and_then(usage)
                .or_else(|| usage(value))
            {
                return Some(found);
            }
            let children = object_members(value, depth + 1)
                .ok()?
                .map(|member| member.map(|(_, value)| value));
            scan_children(children, remaining, depth + 1)
        }
        Some(b'[') => scan_children(array_entries(value, depth + 1).ok()?, remaining, depth + 1),
        _ => None,
    }
}

pub(super) fn scan_usage(value: &str) -> Option<Usage<'_>> {
    let mut remaining = USAGE_SCAN_LIMIT;
    scan(value, &mut remaining, 0)
}
