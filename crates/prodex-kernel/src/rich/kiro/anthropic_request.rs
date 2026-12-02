use crate::{
    KernelError,
    json_scan::{
        output::JsonOutput,
        raw::{array_entries, last_member, last_members},
    },
};

use super::chat_items::{
    request_object, write_call_prefix, write_message_prefix, write_output_prefix, write_text_token,
};

fn write_message(
    output: &mut JsonOutput,
    start: usize,
    role: Option<&str>,
    text: Option<&str>,
) -> Result<(), KernelError> {
    if let Some(text) = text.filter(|text| text.starts_with('"')) {
        output.separator(start)?;
        write_message_prefix(output, role)?;
        output.append(text.as_bytes())?;
        output.append(b"}]}")?;
    }
    Ok(())
}

fn write_content(
    output: &mut JsonOutput,
    start: usize,
    role: Option<&str>,
    content: &str,
) -> Result<(), KernelError> {
    if !content.starts_with('[') {
        return write_message(output, start, role, Some(content));
    }
    for block in array_entries(content, 0)? {
        let block = block?;
        match last_member(block, "type") {
            Some(r#""text""#) => write_message(output, start, role, last_member(block, "text"))?,
            Some(r#""tool_use""#) => {
                let [id, name, input] = last_members(block, ["id", "name", "input"]);
                output.separator(start)?;
                write_call_prefix(output, id, name)?;
                output.quoted(input.unwrap_or("{}"))?;
                output.append(b"}")?;
            }
            Some(r#""tool_result""#) => {
                let [id, content] = last_members(block, ["tool_use_id", "content"]);
                output.separator(start)?;
                write_output_prefix(output, id)?;
                if !write_text_token(output, content)? {
                    output.append(br#""""#)?;
                }
                output.append(b"}")?;
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn rewrite(input: &str, capacity: usize) -> Result<Vec<u8>, KernelError> {
    let root = request_object(input).ok_or(KernelError::InvalidInput)?;
    let [model, stream, system, messages] =
        last_members(root, ["model", "stream", "system", "messages"]);
    let mut output = JsonOutput::new(capacity);
    let write = (|| {
        output.append(b"{")?;
        let start = output.position();
        for (key, value) in [(&br#""model":"#[..], model), (&br#""stream":"#[..], stream)] {
            if let Some(value) = value {
                output.separator(start)?;
                output.append(key)?;
                output.append(value.as_bytes())?;
            }
        }
        output.separator(start)?;
        output.append(br#""input":["#)?;
        let array_start = output.position();
        if let Some(system) = system {
            write_message_prefix(&mut output, Some(r#""system""#))?;
            if !write_text_token(&mut output, Some(system))? {
                output.append(br#""""#)?;
            }
            output.append(b"}]}")?;
        }
        if let Some(messages) = messages.filter(|value| value.starts_with('[')) {
            for message in array_entries(messages, 0)? {
                let [role, content] = last_members(message?, ["role", "content"]);
                if let Some(content) = content {
                    write_content(&mut output, array_start, role, content)?;
                }
            }
        }
        output.append(b"]}")
    })();
    output.finish(write)
}
