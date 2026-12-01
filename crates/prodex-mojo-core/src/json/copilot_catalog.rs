use std::fmt::{self, Write};

use super::{JsonKind, JsonNode};
use crate::MojoError;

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
) -> Result<Vec<u8>, MojoError> {
    if max_entries > i64::MAX as usize {
        return Err(MojoError::InvalidInput);
    }
    let catalog = Catalog::new(nodes, raw)?;
    let mut output = JsonOutput::default();
    match catalog.model_indices(max_entries)? {
        Some(indices) => {
            output
                .write_str("{\"Ok\":[")
                .map_err(|_| MojoError::Capacity)?;
            let mut comma = false;
            for index in indices {
                comma |= catalog
                    .write_model(&mut output, index, comma)
                    .map_err(|_| MojoError::Capacity)?;
            }
            output.write_str("]}").map_err(|_| MojoError::Capacity)?;
        }
        None => {
            write!(
                output,
                "{{\"Err\":\"Copilot model catalog exceeds the hard limit of {max_entries} entries\"}}"
            )
            .map_err(|_| MojoError::Capacity)?;
        }
    }
    Ok(output.0.into_bytes())
}

struct Catalog<'a> {
    nodes: &'a [JsonNode<'a>],
    raw: &'a str,
}

impl<'a> Catalog<'a> {
    fn new(nodes: &'a [JsonNode<'a>], raw: &'a str) -> Result<Self, MojoError> {
        if nodes.is_empty() || nodes.len() > i64::MAX as usize / 80 || raw.is_empty() {
            return Err(MojoError::InvalidInput);
        }
        for (index, node) in nodes.iter().enumerate() {
            // Raw values are emitted verbatim, so their spans must preserve UTF-8.
            if node
                .raw_start
                .checked_add(node.raw_length)
                .and_then(|end| raw.get(node.raw_start..end))
                .is_none()
            {
                return Err(MojoError::InvalidInput);
            }
            match node.parent {
                None if index == 0 => {}
                Some(parent) if parent < index && delimiters(nodes[parent].kind).is_some() => {}
                _ => return Err(MojoError::InvalidInput),
            }
            if let Some(child) = node.first_child
                && (child <= index
                    || delimiters(node.kind).is_none()
                    || nodes
                        .get(child)
                        .is_none_or(|child| child.parent != Some(index)))
            {
                return Err(MojoError::InvalidInput);
            }
            if let Some(sibling) = node.next_sibling
                && (index == 0
                    || sibling <= index
                    || nodes
                        .get(sibling)
                        .is_none_or(|sibling| sibling.parent != node.parent))
            {
                return Err(MojoError::InvalidInput);
            }
        }
        Ok(Self { nodes, raw })
    }

    fn children(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.nodes[index].first_child, |&child| {
            self.nodes[child].next_sibling
        })
    }

    fn field(&self, index: usize, keys: &[&str]) -> Option<usize> {
        if !matches!(self.nodes[index].kind, JsonKind::Object) {
            return None;
        }
        keys.iter().find_map(|key| {
            self.children(index)
                .find(|&child| self.nodes[child].key == *key)
        })
    }

    fn trimmed_text(&self, index: Option<usize>) -> &'a str {
        index
            .map(|index| &self.nodes[index])
            .filter(|node| matches!(node.kind, JsonKind::String))
            .map(|node| node.text.trim())
            .unwrap_or_default()
    }

    fn raw_value(&self, index: usize) -> &'a str {
        let node = &self.nodes[index];
        &self.raw[node.raw_start..node.raw_start + node.raw_length]
    }

    fn token_limit(&self, index: Option<usize>) -> Option<u64> {
        let index = index.filter(|&index| matches!(self.nodes[index].kind, JsonKind::Number))?;
        let raw = self.raw_value(index);
        if !raw.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        raw.parse().ok().filter(|&limit| limit > 1)
    }

    fn model_indices(&self, max_entries: usize) -> Result<Option<Vec<usize>>, MojoError> {
        let mut indices = Vec::new();
        let mut cursor = Some(0);
        while let Some(index) = cursor {
            let node = &self.nodes[index];
            if matches!(node.kind, JsonKind::Array)
                && node
                    .parent
                    .is_some_and(|parent| matches!(self.nodes[parent].kind, JsonKind::Object))
                && MODEL_LIST_KEYS
                    .iter()
                    .any(|key| node.key.eq_ignore_ascii_case(key))
            {
                // Count raw entries before projection and skip nested model lists in each entry.
                for child in self.children(index) {
                    if indices.len() == max_entries {
                        return Ok(None);
                    }
                    indices.try_reserve(1).map_err(|_| MojoError::Capacity)?;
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
            if let Some(sibling) = self.nodes[index].next_sibling {
                return Some(sibling);
            }
            index = self.nodes[index].parent?;
        }
        None
    }

    fn write_model(
        &self,
        out: &mut JsonOutput,
        index: usize,
        comma: bool,
    ) -> Result<bool, fmt::Error> {
        let id = self.trimmed_text(self.field(index, &["id", "model", "slug", "name"]));
        if id.is_empty() {
            return Ok(false);
        }
        let name = self.trimmed_text(self.field(index, &["name", "display_name", "label"]));
        let name = if name.is_empty() { id } else { name };
        let capabilities = self.field(index, &["capabilities"]);
        let limits = capabilities.and_then(|index| self.field(index, &["limits"]));
        let context = self
            .field(
                index,
                &[
                    "context_window",
                    "context_window_tokens",
                    "max_context_tokens",
                    "max_input_tokens",
                ],
            )
            .or_else(|| limits.and_then(|index| self.field(index, &["max_context_window_tokens"])));
        let prompt = self
            .field(index, &["max_prompt_tokens"])
            .or_else(|| limits.and_then(|index| self.field(index, &["max_prompt_tokens"])));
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
            && !matches!(self.nodes[capabilities].kind, JsonKind::Null)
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
            let node = &self.nodes[index];
            if index != root
                && node
                    .parent
                    .is_some_and(|parent| matches!(self.nodes[parent].kind, JsonKind::Object))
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
                out.write_str(self.raw_value(index))?;
            }
            while index != root {
                let node = &self.nodes[index];
                let parent = node.parent.ok_or(fmt::Error)?;
                let kind = self.nodes[parent].kind;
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
        std::iter::successors(start, |&index| self.nodes[index].next_sibling).find(|&index| {
            !matches!(parent_kind, JsonKind::Object)
                || !matches!(self.nodes[index].kind, JsonKind::Null)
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

#[derive(Default)]
struct JsonOutput(String);

impl Write for JsonOutput {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.try_reserve(text.len()).map_err(|_| fmt::Error)?;
        self.0.push_str(text);
        Ok(())
    }
}

impl JsonOutput {
    fn quoted(&mut self, value: &str) -> fmt::Result {
        self.write_char('"')?;
        self.escaped(value)?;
        self.write_char('"')
    }

    fn escaped(&mut self, value: &str) -> fmt::Result {
        let mut start = 0;
        for (index, byte) in value.bytes().enumerate() {
            let replacement = match byte {
                b'"' => r#"\""#,
                b'\\' => r"\\",
                8 => r"\b",
                9 => r"\t",
                10 => r"\n",
                12 => r"\f",
                13 => r"\r",
                0..=31 => {
                    self.write_str(&value[start..index])?;
                    write!(self, "\\u{byte:04x}")?;
                    start = index + 1;
                    continue;
                }
                _ => continue,
            };
            self.write_str(&value[start..index])?;
            self.write_str(replacement)?;
            start = index + 1;
        }
        self.write_str(&value[start..])
    }
}

#[cfg(test)]
#[path = "copilot_catalog_tests.rs"]
mod tests;
