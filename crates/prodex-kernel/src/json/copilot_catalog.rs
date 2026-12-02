use std::fmt::{self, Write};

use super::tree::{JsonOutput, JsonTree};
use super::{JsonKind, JsonNode};
use crate::KernelError;

const MODEL_LIST_KEYS: [&str; 5] = [
    "models",
    "available_models",
    "model_catalog",
    "chat_models",
    "data",
];

/// Transform a Copilot payload into a serialized `Result<Vec<model>, String>`.
pub fn copilot_model_catalog_json(
    nodes: &[JsonNode<'_>],
    raw: &str,
    max_entries: usize,
) -> Result<Vec<u8>, KernelError> {
    if max_entries > i64::MAX as usize || raw.is_empty() {
        return Err(KernelError::InvalidInput);
    }
    let catalog = Catalog {
        tree: JsonTree::new(nodes, raw)?,
    };
    let mut output = JsonOutput::default();
    match catalog.model_indices(max_entries)? {
        Some(indices) => {
            output
                .write_str("{\"Ok\":[")
                .map_err(|_| KernelError::Capacity)?;
            let mut comma = false;
            for index in indices {
                comma |= catalog
                    .write_model(&mut output, index, comma)
                    .map_err(|_| KernelError::Capacity)?;
            }
            output.write_str("]}").map_err(|_| KernelError::Capacity)?;
        }
        None => {
            write!(
                output,
                "{{\"Err\":\"Copilot model catalog exceeds the hard limit of {max_entries} entries\"}}"
            )
            .map_err(|_| KernelError::Capacity)?;
        }
    }
    Ok(output.into_bytes())
}

struct Catalog<'a> {
    tree: JsonTree<'a>,
}

impl<'a> Catalog<'a> {
    fn trimmed_text(&self, index: Option<usize>) -> &'a str {
        index
            .map(|index| &self.tree.nodes[index])
            .filter(|node| matches!(node.kind, JsonKind::String))
            .map(|node| node.text.trim())
            .unwrap_or_default()
    }

    fn token_limit(&self, index: Option<usize>) -> Option<u64> {
        let index =
            index.filter(|&index| matches!(self.tree.nodes[index].kind, JsonKind::Number))?;
        let raw = self.tree.raw_value(index);
        if !raw.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        raw.parse().ok().filter(|&limit| limit > 1)
    }

    fn model_indices(&self, max_entries: usize) -> Result<Option<Vec<usize>>, KernelError> {
        let mut indices = Vec::new();
        let mut cursor = Some(0);
        while let Some(index) = cursor {
            let node = &self.tree.nodes[index];
            if matches!(node.kind, JsonKind::Array)
                && node
                    .parent
                    .is_some_and(|parent| matches!(self.tree.nodes[parent].kind, JsonKind::Object))
                && MODEL_LIST_KEYS
                    .iter()
                    .any(|key| node.key.eq_ignore_ascii_case(key))
            {
                // Count raw entries before projection and skip nested model lists in each entry.
                for child in self.tree.children(index) {
                    if indices.len() == max_entries {
                        return Ok(None);
                    }
                    indices.try_reserve(1).map_err(|_| KernelError::Capacity)?;
                    indices.push(child);
                }
            } else if node.first_child.is_some() {
                cursor = node.first_child;
                continue;
            }
            cursor = self.after_subtree(index);
        }
        Ok(Some(indices))
    }

    fn after_subtree(&self, mut index: usize) -> Option<usize> {
        while index != 0 {
            if let Some(sibling) = self.tree.nodes[index].next_sibling {
                return Some(sibling);
            }
            index = self.tree.nodes[index].parent?;
        }
        None
    }

    fn write_model(
        &self,
        out: &mut JsonOutput,
        index: usize,
        comma: bool,
    ) -> Result<bool, fmt::Error> {
        let id = self.trimmed_text(self.tree.field(index, &["id", "model", "slug", "name"]));
        if id.is_empty() {
            return Ok(false);
        }
        let name = self.trimmed_text(self.tree.field(index, &["name", "display_name", "label"]));
        let name = if name.is_empty() { id } else { name };
        let capabilities = self.tree.field(index, &["capabilities"]);
        let limits = capabilities.and_then(|index| self.tree.field(index, &["limits"]));
        let context = self
            .tree
            .field(
                index,
                &[
                    "context_window",
                    "context_window_tokens",
                    "max_context_tokens",
                    "max_input_tokens",
                ],
            )
            .or_else(|| {
                limits.and_then(|index| self.tree.field(index, &["max_context_window_tokens"]))
            });
        let prompt = self
            .tree
            .field(index, &["max_prompt_tokens"])
            .or_else(|| limits.and_then(|index| self.tree.field(index, &["max_prompt_tokens"])));
        let context = self.token_limit(context);
        let prompt = self.token_limit(prompt);

        if comma {
            out.write_char(',')?;
        }
        out.write_str("{\"id\":")?;
        out.quoted(id)?;
        out.write_str(",\"object\":\"model\",\"owned_by\":\"github-copilot\",\"display_name\":")?;
        out.quoted(name)?;
        out.write_str(",\"description\":\"GitHub Copilot model available for this account: ")?;
        out.escaped(name)?;
        let effective = prompt.or(context).unwrap_or(200_000);
        write!(out, ".\",\"context_window\":{effective}")?;
        out.write_str(
            ",\"input_cost_per_million_microusd\":0,\"output_cost_per_million_microusd\":0",
        )?;
        if let Some(context) = context {
            write!(out, ",\"max_context_window\":{context}")?;
        }
        if let Some(prompt) = prompt {
            write!(out, ",\"max_prompt_tokens\":{prompt}")?;
        }
        if let Some(capabilities) = capabilities
            && !matches!(self.tree.nodes[capabilities].kind, JsonKind::Null)
        {
            out.write_str(",\"capabilities\":")?;
            self.write_capabilities(out, capabilities)?;
        }
        out.write_char('}')?;
        Ok(true)
    }

    // Keep array nulls and raw primitive JSON, while dropping object null fields.
    // Following parent links avoids recursion on deeply nested capabilities.
    fn write_capabilities(&self, out: &mut JsonOutput, root: usize) -> fmt::Result {
        let mut index = root;
        'next_node: loop {
            let node = &self.tree.nodes[index];
            if index != root
                && node
                    .parent
                    .is_some_and(|parent| matches!(self.tree.nodes[parent].kind, JsonKind::Object))
            {
                out.quoted(node.key)?;
                out.write_char(':')?;
            }
            if let Some((opening, closing)) = delimiters(node.kind) {
                out.write_char(opening)?;
                if let Some(child) = self.capability_child(node.first_child, node.kind) {
                    index = child;
                    continue;
                }
                out.write_char(closing)?;
            } else {
                out.write_str(self.tree.raw_value(index))?;
            }
            while index != root {
                let node = &self.tree.nodes[index];
                let parent = node.parent.ok_or(fmt::Error)?;
                let kind = self.tree.nodes[parent].kind;
                if let Some(sibling) = self.capability_child(node.next_sibling, kind) {
                    out.write_char(',')?;
                    index = sibling;
                    continue 'next_node;
                }
                let (_, closing) = delimiters(kind).ok_or(fmt::Error)?;
                out.write_char(closing)?;
                index = parent;
            }
            return Ok(());
        }
    }

    fn capability_child(&self, start: Option<usize>, parent_kind: JsonKind) -> Option<usize> {
        std::iter::successors(start, |&index| self.tree.nodes[index].next_sibling).find(|&index| {
            !matches!(parent_kind, JsonKind::Object)
                || !matches!(self.tree.nodes[index].kind, JsonKind::Null)
        })
    }
}

fn delimiters(kind: JsonKind) -> Option<(char, char)> {
    match kind {
        JsonKind::Object => Some(('{', '}')),
        JsonKind::Array => Some(('[', ']')),
        JsonKind::Null | JsonKind::False | JsonKind::True | JsonKind::Number | JsonKind::String => {
            None
        }
    }
}

#[cfg(test)]
#[path = "copilot_catalog_tests.rs"]
mod tests;
