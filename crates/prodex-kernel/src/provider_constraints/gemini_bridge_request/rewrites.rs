use super::super::gemini_request_json::JsonOutput;
use super::GeminiBridgeRequestKernelInput;
use crate::KernelError::{self, InvalidInput};
use crate::json_scan::{
    MAX_DEPTH,
    raw::{array_spans, last_member_span, object_spans},
    root_value_span,
};

type Result<T> = std::result::Result<T, KernelError>;

pub(super) fn native_project(
    input: GeminiBridgeRequestKernelInput<'_>,
    capacity: usize,
) -> Result<Vec<u8>> {
    let body = input.primary.ok_or(InvalidInput)?;
    let project = input.secondary.ok_or(InvalidInput)?;
    let (Some(root), Some(_)) = (root_value_span(body), root_value_span(project)) else {
        return Ok(body.to_vec());
    };
    let mut output = JsonOutput::new(capacity);
    let write = write_project(&mut output, &body[root], project, 0);
    output.finish(write)
}

fn write_project(
    output: &mut JsonOutput,
    source: &[u8],
    project: &[u8],
    depth: usize,
) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(InvalidInput);
    }
    if !source.starts_with(b"{") {
        return output.append(source);
    }
    output.append(b"{")?;
    let start = output.position();
    for member in object_spans(source, depth + 1)? {
        let (key, value) = member?;
        let (key, value) = (&source[key], &source[value]);
        output.field(start, key)?;
        output.append(b":")?;
        match key {
            b"\"project\"" | b"\"projectId\"" | b"\"cloudaicompanionProject\"" => {
                output.append(project)?;
            }
            b"\"metadata\"" if value.starts_with(b"{") => {
                output.append(b"{")?;
                let metadata_start = output.position();
                for member in object_spans(value, 0)? {
                    let (key, member_value) = member?;
                    let key = &value[key];
                    output.field(metadata_start, key)?;
                    output.append(b":")?;
                    output.append(if key == b"\"duetProject\"" {
                        project
                    } else {
                        &value[member_value]
                    })?;
                }
                output.append(b"}")?;
            }
            b"\"request\"" if value.starts_with(b"{") => {
                write_project(output, value, project, depth + 1)?;
            }
            _ => output.append(value)?,
        }
    }
    output.append(b"}")
}

pub(super) fn without_tool(
    input: GeminiBridgeRequestKernelInput<'_>,
    capacity: usize,
) -> Result<Vec<u8>> {
    let body = input.primary.ok_or(InvalidInput)?;
    let name = input
        .secondary
        .filter(|name| !name.is_empty())
        .ok_or(InvalidInput)?;
    let source = &body[root_value_span(body).ok_or(InvalidInput)?];
    let mut output = JsonOutput::new(capacity);
    let changed = write_without_tool(&mut output, source, name);
    match changed {
        Ok(false) => Ok(b"null".to_vec()),
        _ => output.finish(changed.map(|_| ())),
    }
}

fn write_without_tool(output: &mut JsonOutput, source: &[u8], name: &[u8]) -> Result<bool> {
    let Some(nested_request) = last_member_span(source, b"request") else {
        return write_filtered_object(output, source, name);
    };
    if !source[nested_request].starts_with(b"{") {
        return Err(InvalidInput);
    }
    // The last request member selects the envelope. Every exact request member
    // still has to be a valid object and gets the same filtering.
    output.append(b"{")?;
    let start = output.position();
    let mut changed = false;
    for member in object_spans(source, 0)? {
        let (key, value) = member?;
        let (key, value) = (&source[key], &source[value]);
        output.field(start, key)?;
        output.append(b":")?;
        if key == b"\"request\"" {
            changed |= write_filtered_object(output, value, name)?;
        } else {
            output.append(value)?;
        }
    }
    output.append(b"}")?;
    Ok(changed)
}

fn write_filtered_object(output: &mut JsonOutput, source: &[u8], name: &[u8]) -> Result<bool> {
    let members = object_spans(source, 0)?;
    output.append(b"{")?;
    let start = output.position();
    let mut changed = false;
    for member in members {
        let (key, value) = member?;
        let (key, value) = (&source[key], &source[value]);
        if key == b"\"tools\"" {
            changed |= write_filtered_tools(output, start, key, value, name)?;
        } else {
            output.field(start, key)?;
            output.append(b":")?;
            output.append(value)?;
        }
    }
    output.append(b"}")?;
    Ok(changed)
}

fn write_filtered_tools(
    output: &mut JsonOutput,
    start: usize,
    key: &[u8],
    array: &[u8],
    name: &[u8],
) -> Result<bool> {
    let entries = array_spans(array, 0)?;
    let checkpoint = output.position();
    output.field(start, key)?;
    output.append(b":[")?;
    let array_start = output.position();
    let mut removed = false;
    for entry in entries {
        let entry = &array[entry?];
        if last_member_span(entry, name).is_some() {
            removed = true;
        } else {
            output.separator(array_start)?;
            output.append(entry)?;
        }
    }
    if !removed {
        output.truncate(array_start - 1);
        output.append(array)?;
    } else if output.position() == array_start {
        output.truncate(checkpoint);
    } else {
        output.append(b"]")?;
    }
    Ok(removed)
}

pub(super) fn generate_content_body(
    input: GeminiBridgeRequestKernelInput<'_>,
    capacity: usize,
) -> Result<Vec<u8>> {
    let (Some(model), Some(project), Some(request)) =
        (input.primary, input.secondary, input.tertiary)
    else {
        return Err(InvalidInput);
    };
    if !matches!(input.kind, 0 | 1)
        || [model, project, request]
            .iter()
            .any(|raw| root_value_span(raw).is_none())
    {
        return Err(InvalidInput);
    }
    if input.kind == 0 {
        return Ok(request.to_vec());
    }
    let mut output = JsonOutput::new(capacity);
    output.append(b"{\"model\":")?;
    output.append(model)?;
    output.append(b",\"project\":")?;
    output.append(project)?;
    output.append(b",\"request\":")?;
    output.append(request)?;
    output.append(b"}")?;
    output.finish(Ok(()))
}
