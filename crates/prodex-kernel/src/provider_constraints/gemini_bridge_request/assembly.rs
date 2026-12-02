use super::super::gemini_request_json::{JsonOutput, member};
use super::{GeminiBridgeRequestKernelInput, generation_config};
use crate::KernelError::{self, InvalidInput};
use crate::json_scan::root_value_span;

mod tools;

type Result<T> = std::result::Result<T, KernelError>;

fn fragment(raw: &[u8]) -> Result<&[u8]> {
    Ok(&raw[root_value_span(raw).ok_or(InvalidInput)?])
}

fn write_properties(output: &mut JsonOutput, start: usize, original: &[u8]) -> Result<()> {
    let safety =
        member(original, b"safety_settings").or_else(|| member(original, b"safetySettings"));
    let cached = member(original, b"cached_content").or_else(|| member(original, b"cachedContent"));
    for (field, value) in [
        (b"\"safetySettings\":".as_slice(), safety),
        (
            b"\"cachedContent\":".as_slice(),
            cached.filter(|value| *value != b"null"),
        ),
        (
            b"\"labels\":".as_slice(),
            member(original, b"labels").filter(|value| *value != b"null"),
        ),
    ] {
        if let Some(value) = value {
            output.raw_field(start, field, value)?;
        }
    }
    Ok(())
}

pub(super) fn generate_content(
    input: GeminiBridgeRequestKernelInput<'_>,
    capacity: usize,
) -> Result<Vec<u8>> {
    let original = fragment(input.primary.ok_or(InvalidInput)?)?;
    let contents = input.tertiary.ok_or(InvalidInput)?;
    let config = input.senary.ok_or(InvalidInput)?;
    fragment(contents)?;
    fragment(config)?;
    let mut output = JsonOutput::new(capacity);
    let write = write_content_request(&mut output, input, original, contents, config);
    output.finish(write)
}

fn write_content_request(
    output: &mut JsonOutput,
    input: GeminiBridgeRequestKernelInput<'_>,
    original: &[u8],
    contents: &[u8],
    config: &[u8],
) -> Result<()> {
    output.append(b"{")?;
    let start = output.position();
    for (field, value) in [
        (b"\"systemInstruction\":".as_slice(), input.secondary),
        (b"\"contents\":".as_slice(), Some(contents)),
        (b"\"tools\":".as_slice(), input.quaternary),
        (b"\"toolConfig\":".as_slice(), input.quinary),
        (b"\"generationConfig\":".as_slice(), Some(config)),
    ] {
        if let Some(value) = value {
            output.raw_field(start, field, value)?;
        }
    }
    write_properties(output, start, original)?;
    output.append(b"}")
}

pub(super) fn raw_translator(
    input: GeminiBridgeRequestKernelInput<'_>,
    capacity: usize,
) -> Result<Vec<u8>> {
    let original = fragment(input.primary.ok_or(InvalidInput)?)?;
    let contents = input.tertiary.ok_or(InvalidInput)?;
    let model = input.senary.ok_or(InvalidInput)?;
    if !original.starts_with(b"{") || !model.starts_with(b"\"") {
        return Err(InvalidInput);
    }
    fragment(contents)?;
    fragment(model)?;
    for value in [input.secondary, input.quinary].into_iter().flatten() {
        fragment(value)?;
    }
    let supplemental = input.quaternary.map(fragment).transpose()?;
    let mut output = JsonOutput::new(capacity);
    let write = write_translator(&mut output, input, original, model, contents, supplemental);
    output.finish(write)
}

fn write_translator(
    output: &mut JsonOutput,
    input: GeminiBridgeRequestKernelInput<'_>,
    original: &[u8],
    model: &[u8],
    contents: &[u8],
    supplemental: Option<&[u8]>,
) -> Result<()> {
    output.append(b"{\"model\":")?;
    output.append(model)?;
    output.append(b",\"request\":{")?;
    let start = output.position();
    if let Some(system_instruction) = input.secondary {
        output.raw_field(start, b"\"systemInstruction\":", system_instruction)?;
    }
    output.raw_field(start, b"\"contents\":", contents)?;
    output.field(start, b"\"generationConfig\":")?;
    generation_config::write_translator(output, original, model)?;
    tools::write_tools(output, start, original, supplemental)?;
    if let Some(tool_config) = input.quinary {
        output.raw_field(start, b"\"toolConfig\":", tool_config)?;
    }
    write_properties(output, start, original)?;
    output.append(b"}}")
}
