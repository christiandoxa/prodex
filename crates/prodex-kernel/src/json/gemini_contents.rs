//! Gemini conversation normalization over a borrowed JSON tree.

use std::fmt::{self, Write};

use super::tree::{JsonOutput, JsonTree};
use super::{JsonKind, JsonNode};
use crate::KernelError;

mod coalesce;
mod tool_results;

use coalesce::RoleShape;
use tool_results::Repair;

/// A semantic pass over Gemini contents; the caller retains wire ownership.
#[derive(Clone, Copy, Debug)]
#[repr(i64)]
pub enum GeminiContentOperation {
    Coalesce = 0,
    PairMissingResults = 1,
    RepairOrphanResponses = 2,
    EnforceRoleShape = 3,
    OrderResponses = 4,
}

fn string_field<'a>(tree: &JsonTree<'a>, content: usize, key: &str) -> Option<&'a str> {
    let node = &tree.nodes[tree.field(content, &[key])?];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn role<'a>(tree: &JsonTree<'a>, content: usize) -> Option<&'a str> {
    string_field(tree, content, "role")
}

fn parts(tree: &JsonTree<'_>, content: usize) -> Option<usize> {
    tree.field(content, &["parts"])
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Array))
}

fn write_field_prefix(output: &mut JsonOutput, key: &str) -> fmt::Result {
    output.quoted(key)?;
    output.write_char(':')
}

fn write_element(output: &mut JsonOutput, emitted: &mut bool, raw: &str) -> fmt::Result {
    separate(output, emitted)?;
    output.write_str(raw)
}

fn separate(output: &mut JsonOutput, emitted: &mut bool) -> fmt::Result {
    if std::mem::replace(emitted, true) {
        output.write_char(',')?;
    }
    Ok(())
}

pub fn gemini_content_hardening(
    nodes: &[JsonNode<'_>],
    raw: &str,
    operation: GeminiContentOperation,
) -> Result<Vec<u8>, KernelError> {
    use GeminiContentOperation as Operation;

    let tree = JsonTree::new(nodes, raw)?;
    if !matches!(nodes[0].kind, JsonKind::Array) {
        return Err(KernelError::InvalidInput);
    }
    let mut output = JsonOutput::default();
    match operation {
        Operation::Coalesce => coalesce::write(&tree, &mut output, RoleShape::Preserve),
        Operation::PairMissingResults => {
            tool_results::repair(&tree, &mut output, Repair::MissingResults)
        }
        Operation::RepairOrphanResponses => {
            tool_results::repair(&tree, &mut output, Repair::OrphanResponses)
        }
        Operation::EnforceRoleShape => {
            coalesce::write(&tree, &mut output, RoleShape::ApplyBoundaries)
        }
        Operation::OrderResponses => tool_results::order_responses(&tree, &mut output),
    }
    .map_err(|_| KernelError::Capacity)?;
    Ok(output.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_contents_validate_root_and_links_for_every_operation() {
        let root = JsonNode {
            kind: JsonKind::Array,
            first_child: None,
            next_sibling: None,
            parent: None,
            key: "",
            text: "",
            raw_start: 0,
            raw_length: 2,
        };
        let bad_link = JsonNode {
            first_child: Some(0),
            ..root
        };
        let non_array = JsonNode {
            kind: JsonKind::Object,
            ..root
        };
        for operation in [
            GeminiContentOperation::Coalesce,
            GeminiContentOperation::PairMissingResults,
            GeminiContentOperation::RepairOrphanResponses,
            GeminiContentOperation::EnforceRoleShape,
            GeminiContentOperation::OrderResponses,
        ] {
            assert_eq!(
                gemini_content_hardening(&[root], "[]", operation).unwrap(),
                b"[]"
            );
            for invalid in [bad_link, non_array] {
                assert_eq!(
                    gemini_content_hardening(&[invalid], "[]", operation),
                    Err(KernelError::InvalidInput)
                );
            }
        }
    }
}
