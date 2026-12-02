//! Cache memory estimates from borrowed Serde shape facts.

use super::{JsonKind, JsonNode};
use crate::KernelError;

/// Host representation sizes, acquired with `size_of` at the Serde boundary.
#[derive(Clone, Copy)]
pub struct JsonMemoryLayout {
    pub value_bytes: usize,
    pub bool_bytes: usize,
    pub number_bytes: usize,
}

/// Estimates a synthetic messages array without serializing or copying its payloads.
pub fn conversation_estimated_bytes(
    nodes: &[JsonNode<'_>],
    storage_key_bytes: usize,
    layout: JsonMemoryLayout,
) -> Result<usize, KernelError> {
    let Some((root, elements)) = nodes.split_first() else {
        return Err(KernelError::InvalidInput);
    };
    if !matches!(root.kind, JsonKind::Array)
        || !root.key.is_empty()
        || !root.text.is_empty()
        || layout.value_bytes == 0
        || layout.bool_bytes == 0
        || layout.number_bytes == 0
    {
        return Err(KernelError::InvalidInput);
    }

    // The outer array is synthetic and contributes no cached Value allocation.
    elements.iter().try_fold(storage_key_bytes, |total, node| {
        let payload = match node.kind {
            JsonKind::String => node.text.len(),
            _ if !node.text.is_empty() => return Err(KernelError::InvalidInput),
            JsonKind::False | JsonKind::True => layout.bool_bytes,
            JsonKind::Number => layout.number_bytes,
            JsonKind::Null | JsonKind::Array | JsonKind::Object => 0,
        };
        Ok(total
            .saturating_add(layout.value_bytes)
            .saturating_add(node.key.len())
            .saturating_add(payload))
    })
}

#[cfg(test)]
#[path = "provider_conversation_memory_tests.rs"]
mod tests;
