use std::fmt::{self, Write};

use super::{JsonOutput, JsonTree, parts, role, separate, write_element, write_field_prefix};

const LEADING_PART: &str = r#"{"text":"[Continuing from previous Codex context.]"}"#;
const TRAILING_PART: &str = r#"{"text":"Please continue."}"#;

pub(super) enum RoleShape {
    Preserve,
    ApplyBoundaries,
}

fn user_group(
    output: &mut JsonOutput,
    parts: impl IntoIterator<Item = &'static str>,
) -> fmt::Result {
    output.write_str(r#"{"role":"user","parts":["#)?;
    let mut emitted = false;
    for part in parts {
        write_element(output, &mut emitted, part)?;
    }
    output.write_str("]}")
}

pub(super) fn write(tree: &JsonTree<'_>, output: &mut JsonOutput, shape: RoleShape) -> fmt::Result {
    let shape = matches!(shape, RoleShape::ApplyBoundaries);
    let mut leading =
        shape && tree.children(0).next().and_then(|index| role(tree, index)) == Some("model");
    let mut trailing =
        shape && tree.children(0).last().and_then(|index| role(tree, index)) == Some("model");
    let mut retained = tree
        .children(0)
        .filter(|&content| {
            parts(tree, content).is_some_and(|p| tree.nodes[p].first_child.is_some())
        })
        .peekable();

    output.write_char('[')?;
    if retained.peek().is_none() && (leading || trailing) {
        let parts = [
            leading.then_some(LEADING_PART),
            trailing.then_some(TRAILING_PART),
        ];
        user_group(output, parts.into_iter().flatten())?;
        return output.write_char(']');
    }

    let mut contents_emitted = false;
    while let Some(first) = retained.next() {
        let group_role = role(tree, first).unwrap_or("user");
        if leading && group_role != "user" {
            separate(output, &mut contents_emitted)?;
            user_group(output, [LEADING_PART])?;
            leading = false;
        }
        separate(output, &mut contents_emitted)?;
        output.write_char('{')?;
        if !leading {
            for field in tree.children(first) {
                let key = tree.nodes[field].key;
                if !matches!(key, "role" | "parts") {
                    write_field_prefix(output, key)?;
                    output.write_str(tree.raw_value(field))?;
                    output.write_char(',')?;
                }
            }
        }
        output.write_str(r#""role":"#)?;
        output.quoted(group_role)?;
        output.write_str(r#","parts":["#)?;
        let mut parts_emitted = false;
        if leading {
            write_element(output, &mut parts_emitted, LEADING_PART)?;
            leading = false;
        }
        let group = std::iter::once(first).chain(std::iter::from_fn(|| {
            retained.next_if(|&content| role(tree, content).unwrap_or("user") == group_role)
        }));
        for content in group {
            if let Some(array) = parts(tree, content) {
                for part in tree.children(array) {
                    write_element(output, &mut parts_emitted, tree.raw_value(part))?;
                }
            }
        }
        if trailing && group_role == "user" && retained.peek().is_none() {
            write_element(output, &mut parts_emitted, TRAILING_PART)?;
            trailing = false;
        }
        output.write_str("]}")?;
    }
    if trailing {
        separate(output, &mut contents_emitted)?;
        user_group(output, [TRAILING_PART])?;
    }
    output.write_char(']')
}
