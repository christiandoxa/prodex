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
