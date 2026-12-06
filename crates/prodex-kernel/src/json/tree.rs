use std::fmt::{self, Write};

use super::{JsonKind, JsonNode};
use crate::KernelError;

pub(crate) struct JsonTree<'a> {
    pub(crate) nodes: &'a [JsonNode<'a>],
    raw: &'a str,
}

pub(crate) fn render<E: From<KernelError>>(
    write: impl FnOnce(&mut JsonOutput) -> fmt::Result,
) -> Result<Vec<u8>, E> {
    let mut output = JsonOutput::default();
    write(&mut output).map_err(|_| KernelError::Capacity)?;
    Ok(output.into_bytes())
}

impl<'a> JsonTree<'a> {
    pub(crate) fn new(nodes: &'a [JsonNode<'a>], raw: &'a str) -> Result<Self, KernelError> {
        if nodes.is_empty() || nodes.len() > i64::MAX as usize / 80 {
            return Err(KernelError::InvalidInput);
        }
        for (index, node) in nodes.iter().enumerate() {
            // Raw values are emitted verbatim, so their spans must preserve UTF-8.
            if node
                .raw_start
                .checked_add(node.raw_length)
                .and_then(|end| raw.get(node.raw_start..end))
                .is_none()
            {
                return Err(KernelError::InvalidInput);
            }
            match node.parent {
                None if index == 0 => {}
                Some(parent)
                    if parent < index
                        && matches!(nodes[parent].kind, JsonKind::Array | JsonKind::Object) => {}
                _ => return Err(KernelError::InvalidInput),
            }
            if let Some(child) = node.first_child
                && (child <= index
                    || !matches!(node.kind, JsonKind::Array | JsonKind::Object)
                    || nodes
                        .get(child)
                        .is_none_or(|child| child.parent != Some(index)))
            {
                return Err(KernelError::InvalidInput);
            }
            if let Some(sibling) = node.next_sibling
                && (index == 0
                    || sibling <= index
                    || nodes
                        .get(sibling)
                        .is_none_or(|sibling| sibling.parent != node.parent))
            {
                return Err(KernelError::InvalidInput);
            }
        }
        Ok(Self { nodes, raw })
    }

    pub(crate) fn children(&self, index: usize) -> impl Iterator<Item = usize> + Clone + '_ {
        std::iter::successors(self.nodes[index].first_child, |&child| {
            self.nodes[child].next_sibling
        })
    }

    pub(crate) fn field(&self, index: usize, keys: &[&str]) -> Option<usize> {
        if !matches!(self.nodes[index].kind, JsonKind::Object) {
            return None;
        }
        keys.iter().find_map(|key| {
            self.children(index)
                .find(|&child| self.nodes[child].key == *key)
        })
    }

    pub(crate) fn string_at(&self, index: Option<usize>) -> Option<&'a str> {
        let node = &self.nodes[index?];
        matches!(node.kind, JsonKind::String).then_some(node.text)
    }

    pub(crate) fn string_field(&self, index: usize, keys: &[&str]) -> Option<&'a str> {
        self.string_at(self.field(index, keys))
    }

    pub(crate) fn raw_value(&self, index: usize) -> &'a str {
        let node = &self.nodes[index];
        &self.raw[node.raw_start..node.raw_start + node.raw_length]
    }
}

pub(crate) fn unsigned(tree: &JsonTree<'_>, index: Option<usize>) -> Option<u64> {
    let index = index.filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Number))?;
    crate::json_scan::raw::unsigned_integer(tree.raw_value(index))
}

#[derive(Default)]
pub(crate) struct JsonOutput(String);

impl Write for JsonOutput {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.try_reserve(text.len()).map_err(|_| fmt::Error)?;
        self.0.push_str(text);
        Ok(())
    }
}

impl JsonOutput {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.0.into_bytes()
    }

    pub(crate) fn quoted(&mut self, value: &str) -> fmt::Result {
        self.write_char('"')?;
        self.escaped(value)?;
        self.write_char('"')
    }

    pub(crate) fn escaped(&mut self, value: &str) -> fmt::Result {
        crate::json_scan::write_escaped_json_string(self, value)
    }
}
