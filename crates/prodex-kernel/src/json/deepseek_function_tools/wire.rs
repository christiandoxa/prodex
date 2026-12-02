use std::borrow::Cow;
use std::fmt::Write;

use super::{JsonKind, JsonOutput, JsonTree, KernelError};
use crate::deepseek_strict_schema::normalize;
use crate::json_scan::raw::last_member;

pub(super) fn generic_wire(tool: &str) -> bool {
    let Some(parameters) =
        last_member(tool, "function").and_then(|function| last_member(function, "parameters"))
    else {
        return false;
    };
    last_member(parameters, "additionalProperties") == Some("true")
        && last_member(parameters, "properties").is_none()
        && last_member(parameters, "required").is_none()
}

fn zero_magnitude(raw: &[u8]) -> &[u8] {
    match raw {
        [b'-', b'0', b'.', b'0'] | [b'-', b'0', b'.', b'0', b',' | b']' | b'}', ..] => &raw[1..],
        _ => raw,
    }
}

pub(super) fn canonical_equal(left: &str, right: &str) -> bool {
    let mut left = left.as_bytes();
    let mut right = right.as_bytes();
    let mut quoted = false;
    let mut escaped = false;
    while !left.is_empty() && !right.is_empty() {
        if !quoted {
            left = zero_magnitude(left);
            right = zero_magnitude(right);
        }
        let byte = left[0];
        if byte != right[0] {
            return false;
        }
        if escaped {
            escaped = false;
        } else if quoted && byte == b'\\' {
            escaped = true;
        } else if byte == b'"' {
            quoted = !quoted;
        }
        left = &left[1..];
        right = &right[1..];
    }
    left.is_empty() && right.is_empty()
}

fn raw_field(tree: &JsonTree<'_>, output: &mut JsonOutput, field: usize) -> std::fmt::Result {
    output.quoted(tree.nodes[field].key)?;
    output.write_char(':')?;
    output.write_str(tree.raw_value(field))
}

pub(super) fn tool_value<'a>(
    tree: &JsonTree<'a>,
    tool: usize,
    strict: bool,
) -> Result<Cow<'a, str>, KernelError> {
    let Some(function) = tree
        .field(tool, &["function"])
        .filter(|&function| strict && matches!(tree.nodes[function].kind, JsonKind::Object))
    else {
        return Ok(Cow::Borrowed(tree.raw_value(tool)));
    };
    let parameters = tree.field(function, &["parameters"]);
    let strict_field = tree.field(function, &["strict"]);
    let schema = parameters.map_or(r#"{"type":"object"}"#, |index| tree.raw_value(index));
    let schema = normalize(schema, i64::MAX as usize)?;
    let mut output = JsonOutput::default();

    let render = |output: &mut JsonOutput| -> std::fmt::Result {
        output.write_char('{')?;
        for (index, field) in tree.children(tool).enumerate() {
            if index > 0 {
                output.write_char(',')?;
            }
            if field != function {
                raw_field(tree, output, field)?;
                continue;
            }
            output.quoted(tree.nodes[field].key)?;
            output.write_str(":{")?;
            for member in tree
                .children(function)
                .filter(|&member| Some(member) != parameters && Some(member) != strict_field)
            {
                raw_field(tree, output, member)?;
                output.write_char(',')?;
            }
            output.write_str(r#""parameters":"#)?;
            output.write_str(&schema)?;
            output.write_str(r#","strict":true}"#)?;
        }
        output.write_char('}')
    };
    render(&mut output).map_err(|_| KernelError::Capacity)?;
    String::from_utf8(output.into_bytes())
        .map(Cow::Owned)
        .map_err(|_| KernelError::InvalidOutput)
}

pub(super) fn value_output(value: &str) -> Result<Vec<u8>, KernelError> {
    let mut output = JsonOutput::default();
    write!(output, r#"{{"value":{value}}}"#).map_err(|_| KernelError::Capacity)?;
    Ok(output.into_bytes())
}
