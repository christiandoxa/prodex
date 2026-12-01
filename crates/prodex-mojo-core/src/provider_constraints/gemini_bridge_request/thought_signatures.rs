use super::super::gemini_request_json::{JsonOutput, string_has_non_space};
use super::GeminiBridgeRequestKernelInput;
use crate::MojoError::{self, InvalidInput};
use crate::json_scan::{
    raw::{array_spans, last_member_span, object_spans},
    root_value_span,
};

type Result<T> = std::result::Result<T, MojoError>;

fn source(input: GeminiBridgeRequestKernelInput<'_>) -> Result<&[u8]> {
    if input.kind != 0
        || [
            input.secondary,
            input.tertiary,
            input.quaternary,
            input.quinary,
            input.senary,
            input.septenary,
            input.octonary,
        ]
        .into_iter()
        .any(|part| part.is_some())
    {
        return Err(InvalidInput);
    }
    let raw = input.primary.ok_or(InvalidInput)?;
    Ok(&raw[root_value_span(raw).ok_or(InvalidInput)?])
}

fn member<'a>(object: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    Some(&object[last_member_span(object, key)?])
}

pub(super) fn harden(
    input: GeminiBridgeRequestKernelInput<'_>,
    capacity: usize,
) -> Result<Vec<u8>> {
    let body = source(input)?;
    let mut hardener = Hardener {
        output: JsonOutput::new(capacity),
        injected: 0,
    };
    let write = hardener.write_envelope(body);
    hardener.output.finish(write)
}

#[derive(Clone, Copy)]
enum Scope {
    Contents,
    WrappedRequest,
    Unchanged,
}

struct Hardener {
    output: JsonOutput,
    injected: usize,
}

impl Hardener {
    fn write_envelope(&mut self, body: &[u8]) -> Result<()> {
        self.output.append(b"[")?;
        if body.starts_with(b"{") {
            let scope = if member(body, b"request")
                .and_then(|request| member(request, b"contents"))
                .is_some_and(|contents| contents.starts_with(b"["))
            {
                Scope::WrappedRequest
            } else if member(body, b"contents").is_some_and(|contents| contents.starts_with(b"[")) {
                Scope::Contents
            } else {
                Scope::Unchanged
            };
            self.write_request(body, scope)?;
        } else {
            self.output.append(body)?;
        }
        self.output.append(b",")?;
        self.output.append(self.injected.to_string().as_bytes())?;
        self.output.append(b"]")
    }

    fn write_request(&mut self, body: &[u8], scope: Scope) -> Result<()> {
        self.output.append(b"{")?;
        let start = self.output.position();
        for member in object_spans(body, 0)? {
            let (key, value) = member?;
            let (key, value) = (&body[key], &body[value]);
            self.output.field(start, key)?;
            self.output.append(b":")?;
            match (scope, key) {
                (Scope::Contents, b"\"contents\"") => {
                    self.write_array(value, Self::write_content)?;
                }
                (Scope::WrappedRequest, b"\"request\"") if value.starts_with(b"{") => {
                    self.write_request(value, Scope::Contents)?;
                }
                _ => self.output.append(value)?,
            }
        }
        self.output.append(b"}")
    }

    fn write_array(
        &mut self,
        array: &[u8],
        mut write_item: impl FnMut(&mut Self, &[u8]) -> Result<()>,
    ) -> Result<()> {
        let items = array_spans(array, 0)?;
        self.output.append(b"[")?;
        let start = self.output.position();
        for item in items {
            self.output.separator(start)?;
            write_item(self, &array[item?])?;
        }
        self.output.append(b"]")
    }

    fn write_content(&mut self, content: &[u8]) -> Result<()> {
        if member(content, b"role") != Some(b"\"model\"")
            || !member(content, b"parts").is_some_and(|parts| parts.starts_with(b"["))
        {
            return self.output.append(content);
        }
        self.output.append(b"{")?;
        let start = self.output.position();
        for member in object_spans(content, 0)? {
            let (key, value) = member?;
            let (key, value) = (&content[key], &content[value]);
            self.output.field(start, key)?;
            self.output.append(b":")?;
            if key == b"\"parts\"" {
                self.write_parts(value)?;
            } else {
                self.output.append(value)?;
            }
        }
        self.output.append(b"}")
    }

    fn write_parts(&mut self, parts: &[u8]) -> Result<()> {
        let mut seen_call = false;
        self.write_array(parts, |hardener, part| {
            if seen_call || member(part, b"functionCall").is_none() {
                return hardener.output.append(part);
            }
            seen_call = true;
            if member(part, b"thoughtSignature")
                .or_else(|| member(part, b"thought_signature"))
                .is_some_and(string_has_non_space)
            {
                return hardener.output.append(part);
            }
            hardener.write_injected_part(part)
        })
    }

    fn write_injected_part(&mut self, part: &[u8]) -> Result<()> {
        self.output.append(b"{")?;
        let start = self.output.position();
        for member in object_spans(part, 0)? {
            let (key, value) = member?;
            self.output.field(start, &part[key])?;
            self.output.append(b":")?;
            self.output.append(&part[value])?;
        }
        self.output.field(
            start,
            b"\"thoughtSignature\":\"skip_thought_signature_validator\"",
        )?;
        self.output.append(b"}")?;
        self.injected += 1;
        Ok(())
    }
}

pub(super) fn preserve(
    input: GeminiBridgeRequestKernelInput<'_>,
    capacity: usize,
) -> Result<Vec<u8>> {
    let body = source(input)?;
    let mut output = JsonOutput::new(capacity);
    let write = write_messages(&mut output, body);
    output.finish(write)
}

fn selected_signature(call: &[u8]) -> Option<&[u8]> {
    const LEGACY_KEYS: &[&[u8]] = &[
        b"gemini_thought_signature",
        b"thought_signature",
        b"thoughtSignature",
    ];
    let first_legacy = |object| LEGACY_KEYS.iter().find_map(|key| member(object, key));
    // A present but invalid preferred value suppresses all remaining aliases.
    member(call, b"extra_content")
        .and_then(|extra| member(extra, b"google"))
        .and_then(|google| member(google, b"thought_signature"))
        .or_else(|| first_legacy(call))
        .or_else(|| member(call, b"function").and_then(first_legacy))
        .filter(|signature| string_has_non_space(signature))
}

fn write_messages(output: &mut JsonOutput, body: &[u8]) -> Result<()> {
    let messages = array_spans(body, 0)?;
    output.append(b"[")?;
    let start = output.position();
    for message in messages {
        let message = &body[message?];
        output.separator(start)?;
        write_message(output, message)?;
    }
    output.append(b"]")
}

fn write_message(output: &mut JsonOutput, message: &[u8]) -> Result<()> {
    let Some(calls) = member(message, b"tool_calls").filter(|calls| calls.starts_with(b"[")) else {
        return output.append(message);
    };
    let has_signature = array_spans(calls, 0)?
        .any(|call| call.is_ok_and(|call| selected_signature(&calls[call]).is_some()));
    if !has_signature {
        return output.append(message);
    }
    output.append(b"{")?;
    let start = output.position();
    for entry in object_spans(message, 0)? {
        let (key, value) = entry?;
        let (key, value) = (&message[key], &message[value]);
        output.field(start, key)?;
        output.append(b":")?;
        if key == b"\"tool_calls\"" {
            write_calls(output, value)?;
        } else {
            output.append(value)?;
        }
    }
    output.append(b"}")
}

fn write_calls(output: &mut JsonOutput, calls: &[u8]) -> Result<()> {
    let entries = array_spans(calls, 0)?;
    output.append(b"[")?;
    let start = output.position();
    for call in entries {
        let call = &calls[call?];
        output.separator(start)?;
        if let Some(signature) = selected_signature(call) {
            write_signed_call(output, call, signature)?;
        } else {
            output.append(call)?;
        }
    }
    output.append(b"]")
}

fn write_signed_call(output: &mut JsonOutput, call: &[u8], signature: &[u8]) -> Result<()> {
    output.append(b"{")?;
    let start = output.position();
    let mut wrote_extra = false;
    for entry in object_spans(call, 0)? {
        let (key, value) = entry?;
        let key = &call[key];
        if matches!(
            key,
            b"\"gemini_thought_signature\"" | b"\"thought_signature\"" | b"\"thoughtSignature\""
        ) {
            continue;
        }
        output.field(start, key)?;
        output.append(b":")?;
        if key == b"\"extra_content\"" {
            write_extra_content(output, signature)?;
            wrote_extra = true;
        } else {
            output.append(&call[value])?;
        }
    }
    if !wrote_extra {
        output.field(start, b"\"extra_content\":")?;
        write_extra_content(output, signature)?;
    }
    output.append(b"}")
}

fn write_extra_content(output: &mut JsonOutput, signature: &[u8]) -> Result<()> {
    output.append(b"{\"google\":{\"thought_signature\":")?;
    output.append(signature)?;
    output.append(b"}}")
}
