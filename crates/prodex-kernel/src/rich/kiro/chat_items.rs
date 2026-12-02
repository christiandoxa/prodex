use crate::{
    KernelError,
    json_scan::{
        escaped_char,
        output::JsonOutput,
        raw::{array_entries, last_member, last_members, nonblank_string, string_body},
        root_value_span,
    },
};

fn root_token(input: &str) -> Option<&str> {
    Some(&input[root_value_span(input.as_bytes())?])
}

pub(super) fn request_object(input: &str) -> Option<&str> {
    root_token(input).filter(|value| value.starts_with('{'))
}

fn trimmed_body(token: &str) -> Option<&str> {
    let text = string_body(token)?;
    let mut rest = text;
    let mut start = None;
    let mut end = 0;
    while let Some(character) = rest.chars().next() {
        let tail = &rest[character.len_utf8()..];
        let (character, tail) = if character == '\\' {
            let (decoded, remaining) = escaped_char(tail.as_bytes())?;
            (decoded, &tail[tail.len() - remaining.len()..])
        } else {
            (character, tail)
        };
        if !character.is_whitespace() {
            start.get_or_insert(text.len() - rest.len());
            end = text.len() - tail.len();
        }
        rest = tail;
    }
    Some(&text[start?..end])
}

fn append_quoted_body(output: &mut JsonOutput, body: &str) -> Result<(), KernelError> {
    output.append(b"\"")?;
    output.append(body.as_bytes())?;
    output.append(b"\"")
}

pub(super) fn write_legacy_function(
    output: &mut JsonOutput,
    function: &str,
) -> Result<(), KernelError> {
    let [name, description, parameters] =
        last_members(function, ["name", "description", "parameters"]);
    let Some(name) = name.and_then(trimmed_body) else {
        return Ok(());
    };
    output.append(br#"{"type":"function","function":{"name":"#)?;
    append_quoted_body(output, name)?;
    if let Some(description) = description.and_then(trimmed_body) {
        output.append(br#","description":"#)?;
        append_quoted_body(output, description)?;
    }
    if let Some(parameters) = parameters {
        output.append(br#","parameters":"#)?;
        output.append(parameters.as_bytes())?;
    }
    output.append(b"}}")
}

pub(super) fn write_legacy_choice(
    output: &mut JsonOutput,
    choice: &str,
) -> Result<(), KernelError> {
    if matches!(choice, r#""auto""# | r#""none""#) {
        return output.append(choice.as_bytes());
    }
    if let Some(name) = last_member(choice, "name").and_then(trimmed_body) {
        output.append(br#"{"type":"function","function":{"name":"#)?;
        append_quoted_body(output, name)?;
        output.append(b"}}")?;
    }
    Ok(())
}

pub(super) fn legacy_function(input: &str, capacity: usize) -> Result<Vec<u8>, KernelError> {
    let mut output = JsonOutput::new(capacity);
    let write = request_object(input).map_or(Ok(()), |function| {
        write_legacy_function(&mut output, function)
    });
    output.finish(write)
}

pub(super) fn legacy_choice(input: &str, capacity: usize) -> Result<Vec<u8>, KernelError> {
    let choice = root_token(input).ok_or(KernelError::InvalidInput)?;
    let mut output = JsonOutput::new(capacity);
    let write = write_legacy_choice(&mut output, choice);
    output.finish(write)
}

fn raw_string_or<'a>(token: Option<&'a str>, default: &'a str) -> &'a [u8] {
    token
        .filter(|value| value.starts_with('"'))
        .unwrap_or(default)
        .as_bytes()
}

fn write_text(
    output: &mut JsonOutput,
    value: &str,
    separator: bool,
    depth: usize,
) -> Result<bool, KernelError> {
    if depth > 128 {
        return Err(KernelError::InvalidInput);
    }
    let start = output.position();
    if let Some(body) = string_body(value) {
        if nonblank_string(value) {
            if separator {
                output.append(br"\n")?;
            }
            output.append(body.as_bytes())?;
        }
    } else if value.starts_with('[') {
        for item in array_entries(value, depth + 1)? {
            let item = item?;
            let piece = last_member(item, "text")
                .filter(|item| nonblank_string(item))
                .unwrap_or(item);
            write_text(
                output,
                piece,
                separator || output.position() > start,
                depth + 1,
            )?;
        }
    } else if let Some(piece) = last_member(value, "text").filter(|value| value.starts_with('"')) {
        return write_text(output, piece, separator, depth + 1);
    }
    Ok(output.position() > start)
}

// A failed or empty text projection discards its tentative quote and bytes.
pub(super) fn write_text_token(
    output: &mut JsonOutput,
    value: Option<&str>,
) -> Result<bool, KernelError> {
    let start = output.position();
    output.append(b"\"")?;
    let written = (|| {
        if write_text(output, value.ok_or(KernelError::InvalidInput)?, false, 0)? {
            output.append(b"\"")?;
            Ok(true)
        } else {
            Ok(false)
        }
    })();
    if written != Ok(true) {
        output.truncate(start);
    }
    written.map_err(|_: KernelError| KernelError::InvalidInput)
}

pub(super) fn write_message_prefix(
    output: &mut JsonOutput,
    role: Option<&str>,
) -> Result<(), KernelError> {
    output.append(br#"{"type":"message","role":"#)?;
    output.append(raw_string_or(role, r#""user""#))?;
    output.append(br#","content":[{"type":"input_text","text":"#)
}

pub(super) fn write_call_prefix(
    output: &mut JsonOutput,
    id: Option<&str>,
    name: Option<&str>,
) -> Result<(), KernelError> {
    output.append(br#"{"type":"function_call","call_id":"#)?;
    output.append(raw_string_or(id, r#""call_kiro""#))?;
    output.append(br#","name":"#)?;
    output.append(raw_string_or(name, r#""tool_call""#))?;
    output.append(br#","arguments":"#)
}

pub(super) fn write_output_prefix(
    output: &mut JsonOutput,
    id: Option<&str>,
) -> Result<(), KernelError> {
    output.append(br#"{"type":"function_call_output","call_id":"#)?;
    output.append(raw_string_or(id, r#""call_kiro""#))?;
    output.append(br#","output":"#)
}

fn write_chat_text(
    output: &mut JsonOutput,
    array_start: usize,
    role: Option<&str>,
    content: &str,
) -> Result<(), KernelError> {
    let saved = output.position();
    output.separator(array_start)?;
    let written = (|| {
        write_message_prefix(output, role)?;
        if write_text_token(output, Some(content))? {
            output.append(b"}]}")?;
            Ok(true)
        } else {
            Ok(false)
        }
    })();
    if written != Ok(true) {
        output.truncate(saved);
    }
    written
        .map(|_| ())
        .map_err(|_: KernelError| KernelError::InvalidInput)
}

fn write_call(
    output: &mut JsonOutput,
    array_start: usize,
    id: Option<&str>,
    name: Option<&str>,
    arguments: Option<&str>,
) -> Result<(), KernelError> {
    output.separator(array_start)?;
    write_call_prefix(output, id, name)?;
    output.append(raw_string_or(arguments, r#""{}""#))?;
    output.append(b"}")
}

pub(super) fn write_chat_items(
    output: &mut JsonOutput,
    array_start: usize,
    message: &str,
) -> Result<(), KernelError> {
    let [role, content, calls, legacy, tool_id, call_id, name] = last_members(
        message,
        [
            "role",
            "content",
            "tool_calls",
            "function_call",
            "tool_call_id",
            "call_id",
            "name",
        ],
    );
    if matches!(role, Some(r#""tool""# | r#""function""#)) {
        output.separator(array_start)?;
        write_output_prefix(output, tool_id.or(call_id).or(name))?;
        if content.is_none() || !write_text_token(output, content)? {
            output.append(br#""""#)?;
        }
        return output.append(b"}");
    }
    if let Some(content) = content {
        write_chat_text(output, array_start, role, content)?;
    }
    if role != Some(r#""assistant""#) {
        return Ok(());
    }
    if let Some(calls) = calls {
        if calls.starts_with('[') {
            for call in array_entries(calls, 0)? {
                let [id, function] = last_members(call?, ["id", "function"]);
                if let Some(function) = function.filter(|object| object.starts_with('{')) {
                    let [name, arguments] = last_members(function, ["name", "arguments"]);
                    write_call(output, array_start, id, name, arguments)?;
                }
            }
        }
    } else if let Some(function) = legacy.filter(|object| object.starts_with('{')) {
        let [id, legacy_id, name, arguments] =
            last_members(function, ["call_id", "id", "name", "arguments"]);
        write_call(
            output,
            array_start,
            id.or(legacy_id).or(name),
            name,
            arguments,
        )?;
    }
    Ok(())
}

pub(super) fn chat_message_items(input: &str, capacity: usize) -> Result<Vec<u8>, KernelError> {
    let mut output = JsonOutput::new(capacity);
    let write = (|| {
        output.append(b"[")?;
        let start = output.position();
        if let Some(message) = request_object(input) {
            write_chat_items(&mut output, start, message)?;
        }
        output.append(b"]")
    })();
    output.finish(write)
}
