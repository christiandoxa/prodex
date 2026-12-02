use super::super::{
    gemini_request_json::{JsonOutput, member, string_body, string_has_non_space},
    system_instruction::{self, MessageText, contextual_user, message_text},
};
use super::GeminiBridgeRequestKernelInput;
use crate::KernelError::{self, InvalidInput};
use crate::json_scan::{MAX_DEPTH, raw::array_spans, root_value_span};

mod media;
mod tool_history;

type Result<T> = std::result::Result<T, KernelError>;

pub(super) fn text_contents(
    input: GeminiBridgeRequestKernelInput<'_>,
    capacity: usize,
) -> Result<Vec<u8>> {
    let source = input.primary.ok_or(InvalidInput)?;
    let root = &source[root_value_span(source).ok_or(InvalidInput)?];
    let messages = member(root, b"input");
    let mut output = JsonOutput::new(capacity);
    let write = write_request(&mut output, messages);
    output.finish(write)
}

fn write_request(output: &mut JsonOutput, messages: Option<&[u8]>) -> Result<()> {
    output.append(b"{\"systemInstruction\":")?;
    system_instruction::write_input_instruction(output, messages)?;
    output.append(b",\"contents\":")?;
    write_contents(output, messages)?;
    output.append(b"}")
}

#[derive(PartialEq, Eq)]
enum Role {
    System,
    User,
    Assistant,
    Tool,
}

fn role(message: &[u8]) -> Role {
    match member(message, b"role") {
        Some(b"\"system\"") => Role::System,
        Some(b"\"assistant\"") => Role::Assistant,
        Some(b"\"tool\"") => Role::Tool,
        _ => Role::User,
    }
}

const EMPTY_USER: &[u8] = b"{\"role\":\"user\",\"parts\":[{\"text\":\"\"}]}";

fn write_contents(output: &mut JsonOutput, messages: Option<&[u8]>) -> Result<()> {
    output.append(b"[")?;
    let Some(messages) = messages else {
        output.append(EMPTY_USER)?;
        return output.append(b"]");
    };
    if string_body(messages).is_some() {
        output.append(b"{\"role\":\"user\",\"parts\":[{\"text\":")?;
        output.append(messages)?;
        return output.append(b"}]}]");
    }
    if !messages.starts_with(b"[") {
        output.append(EMPTY_USER)?;
        return output.append(b"]");
    }
    let start = output.position();
    let mut items = array_spans(messages, 0)?
        .map(|item| item.map(|item| &messages[item]))
        .peekable();
    let mut tool_names = tool_history::ToolNames::new();
    while let Some(message) = items.next().transpose()? {
        match role(message) {
            Role::System => {}
            Role::User => {
                if !message_text(message).is_some_and(|plan| contextual_user(message, plan, output))
                {
                    write_user(output, start, message)?;
                }
            }
            Role::Assistant => {
                tool_history::write_assistant(output, start, message, &mut tool_names)?
            }
            Role::Tool => {
                output.field(start, b"{\"role\":\"user\",\"parts\":[")?;
                let parts = output.position();
                tool_history::write_response(output, parts, message, &tool_names)?;
                while let Some(message) =
                    items.next_if(|item| item.as_ref().is_ok_and(|item| role(item) == Role::Tool))
                {
                    tool_history::write_response(output, parts, message?, &tool_names)?;
                }
                output.append(b"]}")?;
            }
        }
    }
    if output.position() == start {
        output.append(EMPTY_USER)?;
    }
    output.append(b"]")
}

fn write_user(output: &mut JsonOutput, start: usize, message: &[u8]) -> Result<()> {
    let checkpoint = output.position();
    output.field(start, b"{\"role\":\"user\",\"parts\":[")?;
    let parts = output.position();
    write_user_value(
        output,
        parts,
        member(message, b"content").unwrap_or(message),
        0,
    )?;
    if output.position() == parts {
        output.truncate(checkpoint);
        Ok(())
    } else {
        output.append(b"]}")
    }
}

fn write_user_value(
    output: &mut JsonOutput,
    parts: usize,
    value: &[u8],
    depth: usize,
) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(InvalidInput);
    }
    match value.first() {
        Some(b'"') => write_text_token(output, parts, value),
        Some(b'[') => {
            for item in array_spans(value, depth + 1)? {
                write_user_value(output, parts, &value[item?], depth + 1)?;
            }
            Ok(())
        }
        Some(b'{') => {
            let checkpoint = output.position();
            media::collect(output, parts, value, depth + 1)?;
            if let Some(token) = member(value, b"text").or_else(|| member(value, b"content")) {
                write_text_token(output, parts, token)?;
            }
            if output.position() == checkpoint {
                write_message_text(
                    output,
                    parts,
                    message_text(value),
                    TextRequirement::Nonblank,
                )?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn write_text_token(output: &mut JsonOutput, parts: usize, token: &[u8]) -> Result<()> {
    if string_has_non_space(token) {
        output.field(parts, b"{\"text\":")?;
        output.append(token)?;
        output.append(b"}")?;
    }
    Ok(())
}

enum TextRequirement {
    Nonempty,
    Nonblank,
}

fn write_message_text(
    output: &mut JsonOutput,
    parts: usize,
    plan: Option<MessageText<'_>>,
    requirement: TextRequirement,
) -> Result<()> {
    let Some(plan) = plan else {
        return Ok(());
    };
    let presence = plan.presence()?;
    let include = match requirement {
        TextRequirement::Nonempty => presence.nonempty,
        TextRequirement::Nonblank => presence.nonblank,
    };
    if include {
        output.field(parts, b"{\"text\":\"")?;
        plan.write_inner(output)?;
        output.append(b"\"}")?;
    }
    Ok(())
}
