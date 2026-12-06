use std::fmt::{self, Write};

use super::{JsonOutput, JsonTree, parts, role, separate, write_element, write_field_prefix};
use crate::gemini_tool_response_order::gemini_tool_response_part_order;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Repair {
    MissingResults,
    OrphanResponses,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FunctionIdentity<'a> {
    id: &'a str,
    name: &'a str,
}

fn functions<'a>(
    tree: &'a JsonTree<'a>,
    content: Option<usize>,
    key: &'static str,
) -> impl Iterator<Item = usize> + Clone + 'a {
    content
        .and_then(|content| parts(tree, content))
        .into_iter()
        .flat_map(move |array| tree.children(array))
        .filter_map(move |part| tree.field(part, &[key]))
}

fn identity<'a>(tree: &JsonTree<'a>, function: usize) -> FunctionIdentity<'a> {
    FunctionIdentity {
        id: tree.string_field(function, &["id"]).unwrap_or_default(),
        name: tree.string_field(function, &["name"]).unwrap_or("unknown"),
    }
}

fn missing<'a>(
    tree: &'a JsonTree<'a>,
    source: usize,
    other: Option<usize>,
    repair: Repair,
) -> impl Iterator<Item = FunctionIdentity<'a>> + Clone + 'a {
    let (key, counterpart) = match repair {
        Repair::MissingResults => ("functionCall", "functionResponse"),
        Repair::OrphanResponses => ("functionResponse", "functionCall"),
    };
    functions(tree, Some(source), key)
        .map(move |function| identity(tree, function))
        .filter(move |&wanted| {
            !functions(tree, other, counterpart).any(|function| identity(tree, function) == wanted)
        })
}

fn append_repairs<'a>(
    output: &mut JsonOutput,
    emitted: &mut bool,
    repairs: impl Iterator<Item = FunctionIdentity<'a>>,
    repair: Repair,
) -> fmt::Result {
    for function in repairs {
        separate(output, emitted)?;
        output.write_str(match repair {
            Repair::MissingResults => r#"{"functionResponse":{"id":"#,
            Repair::OrphanResponses => r#"{"functionCall":{"id":"#,
        })?;
        output.quoted(function.id)?;
        output.write_str(r#","name":"#)?;
        output.quoted(function.name)?;
        output.write_str(match repair {
            Repair::MissingResults => {
                r#","response":{"error":"The tool execution result was missing from the Codex conversation history. Treat this tool result as unavailable and recover by inspecting current workspace state before continuing."}}}"#
            }
            Repair::OrphanResponses => {
                r#","args":{}},"thoughtSignature":"skip_thought_signature_validator"}"#
            }
        })?;
    }
    Ok(())
}

fn write_synthetic<'a>(
    output: &mut JsonOutput,
    repairs: impl Iterator<Item = FunctionIdentity<'a>>,
    repair: Repair,
) -> fmt::Result {
    output.write_str(match repair {
        Repair::MissingResults => r#"{"role":"user","parts":["#,
        Repair::OrphanResponses => r#"{"role":"model","parts":["#,
    })?;
    let mut emitted = false;
    append_repairs(output, &mut emitted, repairs, repair)?;
    output.write_str("]}")
}

fn write_extended<'a>(
    tree: &JsonTree<'a>,
    output: &mut JsonOutput,
    content: usize,
    repairs: impl Iterator<Item = FunctionIdentity<'a>> + Clone,
    repair: Repair,
) -> fmt::Result {
    output.write_char('{')?;
    let mut fields_emitted = false;
    for field in tree.children(content) {
        separate(output, &mut fields_emitted)?;
        let key = tree.nodes[field].key;
        write_field_prefix(output, key)?;
        if key == "parts" {
            output.write_char('[')?;
            let mut parts_emitted = false;
            for part in tree.children(field) {
                write_element(output, &mut parts_emitted, tree.raw_value(part))?;
            }
            append_repairs(output, &mut parts_emitted, repairs.clone(), repair)?;
            output.write_char(']')?;
        } else {
            output.write_str(tree.raw_value(field))?;
        }
    }
    output.write_char('}')
}

pub(super) fn repair(tree: &JsonTree<'_>, output: &mut JsonOutput, repair: Repair) -> fmt::Result {
    output.write_char('[')?;
    let mut contents = tree.children(0).peekable();
    let mut previous = None;
    let mut emitted = false;
    while let Some(current) = contents.next() {
        let current_role = role(tree, current);
        let previous_model = previous.filter(|&index| role(tree, index) == Some("model"));
        let next_user = contents
            .peek()
            .copied()
            .filter(|&index| role(tree, index) == Some("user"));

        if repair == Repair::OrphanResponses
            && current_role == Some("user")
            && previous_model.is_none()
        {
            let repairs = missing(tree, current, None, repair);
            if repairs.clone().next().is_some() {
                separate(output, &mut emitted)?;
                write_synthetic(output, repairs, repair)?;
            }
        }

        let source = match repair {
            Repair::OrphanResponses if current_role == Some("model") => next_user,
            Repair::MissingResults if current_role == Some("user") => previous_model,
            _ => None,
        };
        separate(output, &mut emitted)?;
        let repairs = source
            .filter(|_| parts(tree, current).is_some())
            .map(|source| missing(tree, source, Some(current), repair));
        if let Some(repairs) = repairs.filter(|repairs| repairs.clone().next().is_some()) {
            write_extended(tree, output, current, repairs, repair)?;
        } else {
            output.write_str(tree.raw_value(current))?;
        }

        if repair == Repair::MissingResults
            && current_role == Some("model")
            && next_user.and_then(|index| parts(tree, index)).is_none()
        {
            let repairs = missing(tree, current, None, repair);
            if repairs.clone().next().is_some() {
                separate(output, &mut emitted)?;
                write_synthetic(output, repairs, repair)?;
            }
        }
        previous = Some(current);
    }
    output.write_char(']')
}

pub(super) fn order_responses(tree: &JsonTree<'_>, output: &mut JsonOutput) -> fmt::Result {
    output.write_char('[')?;
    let mut previous = None;
    let mut emitted = false;
    let mut call_ids = Vec::new();
    let mut indices = Vec::new();
    let mut response_ids = Vec::new();
    for current in tree.children(0) {
        separate(output, &mut emitted)?;
        let user_parts = parts(tree, current).filter(|_| role(tree, current) == Some("user"));
        let previous_model = previous.filter(|&index| role(tree, index) == Some("model"));
        call_ids.clear();
        if let Some(array) = user_parts {
            for function in functions(tree, previous_model, "functionCall") {
                call_ids.try_reserve(1).map_err(|_| fmt::Error)?;
                call_ids.push(tree.string_field(function, &["id"]).unwrap_or_default());
            }
            if !call_ids.is_empty() {
                indices.clear();
                response_ids.clear();
                for part in tree.children(array) {
                    indices.try_reserve(1).map_err(|_| fmt::Error)?;
                    response_ids.try_reserve(1).map_err(|_| fmt::Error)?;
                    indices.push(part);
                    response_ids.push(
                        tree.field(part, &["functionResponse"]).map(|response| {
                            tree.string_field(response, &["id"]).unwrap_or_default()
                        }),
                    );
                }
                let order = gemini_tool_response_part_order(&call_ids, &response_ids)
                    .map_err(|_| fmt::Error)?;
                write_reordered(tree, output, current, array, &indices, &order)?;
                previous = Some(current);
                continue;
            }
        }
        output.write_str(tree.raw_value(current))?;
        previous = Some(current);
    }
    output.write_char(']')
}

fn write_reordered(
    tree: &JsonTree<'_>,
    output: &mut JsonOutput,
    current: usize,
    parts: usize,
    indices: &[usize],
    order: &[usize],
) -> fmt::Result {
    output.write_char('{')?;
    let mut fields_emitted = false;
    for field in tree.children(current) {
        separate(output, &mut fields_emitted)?;
        write_field_prefix(output, tree.nodes[field].key)?;
        if field == parts {
            output.write_char('[')?;
            let mut parts_emitted = false;
            for &position in order {
                write_element(
                    output,
                    &mut parts_emitted,
                    tree.raw_value(indices[position]),
                )?;
            }
            output.write_char(']')?;
        } else {
            output.write_str(tree.raw_value(field))?;
        }
    }
    output.write_char('}')
}
