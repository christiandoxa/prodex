use super::gemini_request_json::{JsonOutput, member, string_body, string_has_non_space};
use crate::KernelError::{self, InvalidInput};
use crate::json_scan::{
    consume_legacy_codepoint, legacy_unicode_space, raw::array_spans, root_value_span,
};

type Result<T> = std::result::Result<T, KernelError>;

#[derive(Clone, Copy)]
pub(super) enum MessageText<'a> {
    String(&'a [u8]),
    Parts(&'a [u8]),
}

pub(super) fn message_text(message: &[u8]) -> Option<MessageText<'_>> {
    if let Some(content) = member(message, b"content") {
        match content.first() {
            Some(b'"') => return Some(MessageText::String(content)),
            Some(b'[') => return Some(MessageText::Parts(content)),
            _ => {}
        }
    }
    member(message, b"text")
        .filter(|token| token.starts_with(b"\""))
        .map(MessageText::String)
}

#[derive(Default)]
pub(super) struct TextPresence {
    pub(super) nonempty: bool,
    pub(super) nonblank: bool,
}

impl MessageText<'_> {
    pub(super) fn for_each_token(self, mut visit: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
        match self {
            Self::String(token) => visit(token),
            Self::Parts(parts) => {
                for part in array_spans(parts, 0)? {
                    let part = &parts[part?];
                    if let Some(token) = member(part, b"text")
                        .or_else(|| member(part, b"content"))
                        .filter(|token| token.starts_with(b"\""))
                    {
                        visit(token)?;
                    }
                }
                Ok(())
            }
        }
    }

    pub(super) fn presence(self) -> Result<TextPresence> {
        let mut count = 0;
        let mut presence = TextPresence::default();
        self.for_each_token(|token| {
            count += 1;
            presence.nonempty |= token.len() > 2;
            presence.nonblank |= string_has_non_space(token);
            Ok(())
        })?;
        presence.nonempty |= count > 1;
        Ok(presence)
    }

    pub(super) fn write_inner(self, output: &mut JsonOutput) -> Result<()> {
        let mut written = false;
        self.for_each_token(|token| {
            if written {
                output.append(b"\\n")?;
            }
            written = true;
            output.append(string_body(token).ok_or(InvalidInput)?)
        })
    }
}

const CONTEXTUAL_PREFIXES: &[&[u8]] = &[
    b"# AGENTS.md instructions for ",
    b"<environment_context>",
    b"<permissions instructions>",
    b"<collaboration_mode>",
    b"<skills_instructions>",
    b"<plugins_instructions>",
    b"<model_switch>",
    b"<personality_spec>",
    b"<realtime_conversation>",
];

fn starts_decoded(mut input: &[u8], expected: &[u8]) -> bool {
    for &byte in expected {
        let Some((codepoint, tail)) = consume_legacy_codepoint(input) else {
            return false;
        };
        if codepoint != u32::from(byte) {
            return false;
        }
        input = tail;
    }
    true
}

fn has_contextual_prefix(mut input: &[u8]) -> bool {
    while !input.is_empty() {
        let Some((codepoint, tail)) = consume_legacy_codepoint(input) else {
            return false;
        };
        if !legacy_unicode_space(codepoint) {
            break;
        }
        input = tail;
    }
    CONTEXTUAL_PREFIXES
        .iter()
        .any(|prefix| starts_decoded(input, prefix))
}

fn decoded_nonblank(mut input: &[u8]) -> bool {
    while !input.is_empty() {
        let Some((codepoint, tail)) = consume_legacy_codepoint(input) else {
            return true;
        };
        if !legacy_unicode_space(codepoint) {
            return true;
        }
        input = tail;
    }
    false
}

fn is_contextual_text(inner: &[u8]) -> bool {
    if has_contextual_prefix(inner) {
        return true;
    }
    let mut chunk_start = 0;
    let mut previous_newline = None;
    let mut remaining = inner;
    while !remaining.is_empty() {
        let Some((codepoint, tail)) = consume_legacy_codepoint(remaining) else {
            return false;
        };
        if codepoint == 10 {
            if let Some(newline) = previous_newline.take() {
                let chunk = &inner[chunk_start..newline];
                if decoded_nonblank(chunk) && !has_contextual_prefix(chunk) {
                    return false;
                }
                chunk_start = inner.len() - tail.len();
            } else {
                previous_newline = Some(inner.len() - remaining.len());
            }
        } else {
            previous_newline = None;
        }
        remaining = tail;
    }
    let last = &inner[chunk_start..];
    !decoded_nonblank(last) || has_contextual_prefix(last)
}

pub(super) fn contextual_user(
    message: &[u8],
    plan: MessageText<'_>,
    output: &mut JsonOutput,
) -> bool {
    if member(message, b"role").is_some_and(|role| role.starts_with(b"\"") && role != b"\"user\"") {
        return false;
    }
    let checkpoint = output.position();
    let write = output
        .append(b"\"")
        .and_then(|()| plan.write_inner(output))
        .and_then(|()| output.append(b"\""));
    let contextual = write.is_ok()
        && string_body(output.written_from(checkpoint)).is_some_and(is_contextual_text);
    output.truncate(checkpoint);
    contextual
}

pub(super) fn write_from_request(output: &mut JsonOutput, source: &[u8]) -> Result<()> {
    let root = &source[root_value_span(source).ok_or(InvalidInput)?];
    write_input_instruction(output, member(root, b"input"))
}

pub(super) fn write_input_instruction(output: &mut JsonOutput, input: Option<&[u8]>) -> Result<()> {
    let Some(items) = input.filter(|value| value.starts_with(b"[")) else {
        return output.append(b"null");
    };
    let mut has_nonblank = false;
    let mut contextual_count = 0;
    let mut contextual_nonempty = false;
    for item in array_spans(items, 0)? {
        let message = &items[item?];
        let Some(plan) = message_text(message) else {
            continue;
        };
        if member(message, b"role") == Some(b"\"system\"") {
            has_nonblank |= plan.presence()?.nonblank;
        } else if contextual_user(message, plan, output) {
            let presence = plan.presence()?;
            contextual_count += 1;
            contextual_nonempty |= presence.nonempty;
            has_nonblank |= presence.nonblank;
        }
    }
    if !has_nonblank {
        return output.append(b"null");
    }
    output.append(b"{\"parts\":[{\"text\":\"")?;
    let mut wrote = false;
    for item in array_spans(items, 0)? {
        let message = &items[item?];
        if member(message, b"role") == Some(b"\"system\"")
            && let Some(plan) = message_text(message)
            && plan.presence()?.nonblank
        {
            write_grouped_text(output, &mut wrote, plan)?;
        }
    }
    if contextual_count > 1 || contextual_nonempty {
        for item in array_spans(items, 0)? {
            let message = &items[item?];
            if let Some(plan) = message_text(message)
                && contextual_user(message, plan, output)
            {
                write_grouped_text(output, &mut wrote, plan)?;
            }
        }
    }
    output.append(b"\"}]}")
}

fn write_grouped_text(
    output: &mut JsonOutput,
    wrote: &mut bool,
    message: MessageText<'_>,
) -> Result<()> {
    if *wrote {
        output.append(b"\\n\\n")?;
    }
    *wrote = true;
    message.write_inner(output)
}
