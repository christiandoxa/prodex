use std::fmt::{self, Write};

use crate::json::tree::JsonOutput;
use crate::json_scan::{
    skip_whitespace,
    strict::{OPENAI_ARGUMENTS, consume_unicode_unit},
};

pub(crate) fn write_arguments(output: &mut JsonOutput, name: &str, arguments: &str) -> fmt::Result {
    if let Some(offset) = insertion_offset(name, arguments) {
        let (prefix, suffix) = arguments.split_at(offset);
        output.write_char('"')?;
        output.escaped(prefix)?;
        output.write_str("rtk ")?;
        output.escaped(suffix)?;
        output.write_char('"')
    } else {
        output.quoted(arguments)
    }
}

pub(crate) fn insertion_offset(name: &str, arguments: &str) -> Option<usize> {
    if !matches!(name, "functions.exec_command" | "exec_command") {
        return None;
    }
    let input = arguments.as_bytes();
    let mut remaining = skip_whitespace(input.strip_prefix(b"{")?);
    let mut command = None;
    loop {
        let after_key = OPENAI_ARGUMENTS.consume_string(remaining)?;
        let key = &remaining[1..remaining.len() - after_key.len() - 1];
        let value = skip_whitespace(skip_whitespace(after_key).strip_prefix(b":")?);
        let tail = OPENAI_ARGUMENTS.consume_value(value, 0)?;
        if is_command_key(key) {
            let fragment = &value[..value.len() - tail.len()];
            let content_offset = input.len() - value.len() + 1;
            // The last cmd field wins, including a non-string or escaped value.
            command = fragment
                .strip_prefix(b"\"")
                .and_then(|value| value.strip_suffix(b"\""))
                .filter(|value| !value.contains(&b'\\'))
                .map(|value| (content_offset, value));
        }
        remaining = skip_whitespace(tail);
        if let Some(after_object) = remaining.strip_prefix(b"}") {
            if !skip_whitespace(after_object).is_empty() {
                return None;
            }
            let (offset, command) = command?;
            let command = std::str::from_utf8(command).ok()?.trim();
            return (!command.is_empty() && !command.starts_with("rtk ")).then_some(offset);
        }
        remaining = skip_whitespace(remaining.strip_prefix(b",")?);
    }
}

fn is_command_key(mut key: &[u8]) -> bool {
    for &expected in b"cmd" {
        if let Some(escaped) = key.strip_prefix(b"\\u") {
            let Some((unit, tail)) = consume_unicode_unit(escaped) else {
                return false;
            };
            if unit != u16::from(expected) {
                return false;
            }
            key = tail;
        } else if let Some(tail) = key.strip_prefix(&[expected]) {
            key = tail;
        } else {
            return false;
        }
    }
    key.is_empty()
}
