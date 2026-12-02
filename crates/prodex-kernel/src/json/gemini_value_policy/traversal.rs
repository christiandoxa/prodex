use std::fmt::{self, Write};

use super::{JsonKind, JsonOutput, JsonTree, string_at};

#[derive(Clone, Copy)]
pub(super) enum Collection {
    Strings,
    Paths,
    InputTexts,
}

fn selected_child(
    tree: &JsonTree<'_>,
    parent: usize,
    keys: &[&str],
    after: Option<usize>,
) -> Option<usize> {
    let mut candidates = keys.iter().filter_map(|&key| tree.field(parent, &[key]));
    if let Some(previous) = after {
        candidates.position(|index| index == previous)?;
    }
    candidates.next()
}

fn walk(
    tree: &JsonTree<'_>,
    root: usize,
    object_keys: &[&str],
    mut visit: impl FnMut(usize) -> fmt::Result,
) -> fmt::Result {
    let mut cursor = root;
    'visit: loop {
        visit(cursor)?;
        let node = &tree.nodes[cursor];
        let child = match node.kind {
            JsonKind::Array => node.first_child,
            JsonKind::Object => selected_child(tree, cursor, object_keys, None),
            _ => None,
        };
        if let Some(child) = child {
            cursor = child;
            continue;
        }
        // Parent links keep traversal iterative for deeply nested values.
        while cursor != root
            && let Some(parent) = tree.nodes[cursor].parent
        {
            let sibling = match tree.nodes[parent].kind {
                JsonKind::Array => tree.nodes[cursor].next_sibling,
                JsonKind::Object => selected_child(tree, parent, object_keys, Some(cursor)),
                _ => None,
            };
            if let Some(sibling) = sibling {
                cursor = sibling;
                continue 'visit;
            }
            cursor = parent;
        }
        return Ok(());
    }
}

fn separate(output: &mut JsonOutput, emitted: &mut bool) -> fmt::Result {
    if std::mem::replace(emitted, true) {
        output.write_char(',')?;
    }
    Ok(())
}

pub(super) fn collect(
    tree: &JsonTree<'_>,
    collection: Collection,
    output: &mut JsonOutput,
) -> fmt::Result {
    output.write_char('[')?;
    if let Some(root) = tree.field(0, &["value"]) {
        let mut emitted = false;
        let object_keys: &[&str] = if matches!(collection, Collection::InputTexts) {
            &["content"]
        } else {
            &[]
        };
        walk(tree, root, object_keys, |index| {
            let node = &tree.nodes[index];
            let text = match (collection, node.kind) {
                (Collection::Paths, JsonKind::String) => {
                    let text = node.text.trim();
                    (!text.is_empty()).then_some(text)
                }
                (_, JsonKind::String) => Some(node.text),
                (Collection::InputTexts, JsonKind::Object) => {
                    string_at(tree, tree.field(index, &["text", "content"]))
                }
                _ => None,
            };
            if let Some(text) = text {
                separate(output, &mut emitted)?;
                output.quoted(text)?;
            }
            Ok(())
        })?;
    }
    output.write_char(']')
}

pub(super) fn media_indices(tree: &JsonTree<'_>, output: &mut JsonOutput) -> fmt::Result {
    let mut emitted = false;
    output.write_char('[')?;
    walk(tree, 0, &["content"], |index| {
        if matches!(tree.nodes[index].kind, JsonKind::Object) {
            separate(output, &mut emitted)?;
            write!(output, "{index}")?;
        }
        Ok(())
    })?;
    output.write_char(']')
}

pub(super) fn system_corpus(tree: &JsonTree<'_>, output: &mut JsonOutput) -> fmt::Result {
    output.write_char('"')?;
    for message in tree.children(0) {
        if string_at(tree, tree.field(message, &["role"])) != Some("system") {
            continue;
        }
        if let Some(content) = tree.field(message, &["content"]) {
            walk(
                tree,
                content,
                &["text", "content", "input", "output"],
                |index| {
                    if let Some(text) = string_at(tree, Some(index)) {
                        output.escaped(text)?;
                        output.write_str("\\n")?;
                    }
                    Ok(())
                },
            )?;
        }
        output.write_str("\\n")?;
    }
    output.write_char('"')
}
