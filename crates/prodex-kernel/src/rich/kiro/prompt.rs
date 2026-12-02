use crate::{
    KernelError,
    json_scan::{
        escaped_char,
        output::JsonOutput,
        raw::{array_entries, last_member, nonblank_string, string_body},
        root_value_span,
    },
};

fn write_decoded(output: &mut JsonOutput, mut content: &str) -> Result<(), KernelError> {
    while let Some((literal, encoded)) = content.split_once('\\') {
        output.append(literal.as_bytes())?;
        let (character, tail) =
            escaped_char(encoded.as_bytes()).ok_or(KernelError::InvalidInput)?;
        output.append(character.encode_utf8(&mut [0; 4]).as_bytes())?;
        content = &encoded[encoded.len() - tail.len()..];
    }
    output.append(content.as_bytes())
}

fn write_text(
    output: &mut JsonOutput,
    token: Option<&str>,
    separator: bool,
    depth: usize,
) -> Result<bool, KernelError> {
    if depth > 128 {
        return Err(KernelError::InvalidInput);
    }
    let Some(token) = token else {
        return Ok(false);
    };
    let start = output.position();
    if let Some(content) = string_body(token) {
        if !nonblank_string(token) {
            return Ok(false);
        }
        if separator {
            output.append(b"\n")?;
        }
        write_decoded(output, content)?;
    } else if token.starts_with('[') {
        for item in array_entries(token, depth + 1)? {
            let separator = separator || output.position() > start;
            write_text(output, Some(item?), separator, depth + 1)?;
        }
    } else if token.starts_with('{') {
        let text = last_member(token, "text").filter(|value| value.starts_with('"'));
        if text.is_some() {
            return write_text(output, text, separator, depth + 1);
        }
        if !write_text(output, last_member(token, "content"), separator, depth + 1)? {
            return write_text(output, last_member(token, "output"), separator, depth + 1);
        }
    }
    Ok(output.position() > start)
}

fn write_message(output: &mut JsonOutput, message: &str) -> Result<(), KernelError> {
    write_text(output, last_member(message, "content"), false, 0)?;
    if let Some(calls) = last_member(message, "tool_calls").filter(|value| value.starts_with('[')) {
        for call in array_entries(calls, 0)? {
            let function = last_member(call?, "function").unwrap_or_default();
            let name = last_member(function, "name")
                .and_then(string_body)
                .unwrap_or("tool_call");
            let arguments = last_member(function, "arguments")
                .and_then(string_body)
                .unwrap_or("{}");
            if output.position() > 0 {
                output.append(b"\n")?;
            }
            output.append(b"Tool call ")?;
            write_decoded(output, name)?;
            output.append(b": ")?;
            write_decoded(output, arguments)?;
        }
    }
    Ok(())
}

pub(super) fn from_chat_messages(input: &str, capacity: usize) -> Result<Vec<u8>, KernelError> {
    let span = root_value_span(input.as_bytes()).ok_or(KernelError::InvalidInput)?;
    let mut output = JsonOutput::new(capacity);
    let write = (|| {
        for message in array_entries(&input[span], 0)? {
            let message = message?;
            let mut block = JsonOutput::new(capacity - output.position());
            let write = write_message(&mut block, message);
            let block = block.finish(write)?;
            let block = std::str::from_utf8(&block)
                .map_err(|_| KernelError::InvalidOutput)?
                .trim();
            if block.is_empty() {
                continue;
            }
            let role = match last_member(message, "role") {
                Some(r#""system""#) => "System",
                Some(r#""assistant""#) => "Assistant",
                Some(r#""tool""#) => "Tool",
                _ => "User",
            };
            if output.position() > 0 {
                output.append(b"\n\n")?;
            }
            output.append(role.as_bytes())?;
            output.append(b":\n")?;
            output.append(block.as_bytes())?;
        }
        if output.position() == 0 {
            output.append(b"User:\n")?;
        }
        Ok(())
    })();
    output.finish(write)
}
