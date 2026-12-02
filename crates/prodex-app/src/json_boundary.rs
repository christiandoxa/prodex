//! Bounded application JSON validation and Serde acquisition.
use anyhow::{Context, Result, bail};
use prodex_kernel::json::{JsonKind, JsonNode};
use std::io::{self, Write};

pub(crate) const APP_JSON_MAX_BYTES: usize = 64 * 1024 * 1024;
pub(crate) const APP_JSON_MAX_NODES: usize = 1_048_576;

pub(crate) struct AppJsonTree<'a> {
    pub(crate) nodes: Vec<JsonNode<'a>>,
    bounds: JsonBounds,
}

#[derive(Default)]
struct JsonBounds {
    nodes: usize,
    decoded_bytes: usize,
}

impl JsonBounds {
    fn include(&mut self, value: &serde_json::Value, key: &str) -> Result<()> {
        if self.nodes >= APP_JSON_MAX_NODES {
            bail!("kernel application JSON tree exceeded its ABI bound");
        }
        self.decoded_bytes = self
            .decoded_bytes
            .checked_add(key.len())
            .and_then(|count| count.checked_add(value.as_str().map_or(0, str::len)))
            .filter(|count| *count <= APP_JSON_MAX_BYTES)
            .context("kernel application decoded JSON exceeded its ABI bound")?;
        self.nodes += 1;
        Ok(())
    }
}

struct JsonWireBudget(usize);

impl Write for JsonWireBudget {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(bytes.len())
            .ok_or_else(|| io::Error::other("application JSON exceeded its encoded byte limit"))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Check the application node and byte limits with a counting writer.
pub(crate) fn validate_app_json_value(value: &serde_json::Value) -> Result<()> {
    validate_app_json_value_without_wire(value)?;
    serde_json::to_writer(JsonWireBudget(APP_JSON_MAX_BYTES), value)
        .context("failed to validate application JSON encoding")
}

/// Check the node count and decoded key and text bytes.
pub(crate) fn validate_app_json_value_without_wire(value: &serde_json::Value) -> Result<()> {
    fn visit(value: &serde_json::Value, key: &str, bounds: &mut JsonBounds) -> Result<()> {
        bounds.include(value, key)?;
        match value {
            serde_json::Value::Array(items) => {
                items.iter().try_for_each(|item| visit(item, "", bounds))
            }
            serde_json::Value::Object(fields) => fields
                .iter()
                .try_for_each(|(key, item)| visit(item, key, bounds)),
            serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::String(_) => Ok(()),
        }
    }

    visit(value, "", &mut JsonBounds::default())
}

/// Acquires decoded fields for kernels that never read JSON wire spans.
pub(crate) fn app_json_tree_without_wire(value: &serde_json::Value) -> Result<AppJsonTree<'_>> {
    let mut tree = AppJsonTree {
        nodes: Vec::new(),
        bounds: JsonBounds::default(),
    };
    append_json_node(value, "", None, &mut tree)?;
    Ok(tree)
}

fn append_json_node<'a>(
    value: &'a serde_json::Value,
    key: &'a str,
    parent: Option<usize>,
    tree: &mut AppJsonTree<'a>,
) -> Result<usize> {
    tree.bounds.include(value, key)?;
    tree.nodes
        .try_reserve(1)
        .map_err(|_| anyhow::anyhow!("failed to allocate application JSON nodes"))?;
    let index = tree.nodes.len();
    let kind = match value {
        serde_json::Value::Null => JsonKind::Null,
        serde_json::Value::Bool(false) => JsonKind::False,
        serde_json::Value::Bool(true) => JsonKind::True,
        serde_json::Value::Number(_) => JsonKind::Number,
        serde_json::Value::String(_) => JsonKind::String,
        serde_json::Value::Array(_) => JsonKind::Array,
        serde_json::Value::Object(_) => JsonKind::Object,
    };
    tree.nodes.push(JsonNode {
        kind,
        first_child: None,
        next_sibling: None,
        parent,
        key,
        text: value.as_str().unwrap_or_default(),
        raw_start: 0,
        raw_length: 0,
    });
    match value {
        serde_json::Value::Array(values) => append_json_array(values, index, tree)?,
        serde_json::Value::Object(values) => append_json_object(values, index, tree)?,
        _ => {}
    }
    Ok(index)
}

fn append_json_array<'a>(
    values: &'a [serde_json::Value],
    index: usize,
    tree: &mut AppJsonTree<'a>,
) -> Result<()> {
    let mut previous = None;
    for value in values {
        let child = append_json_node(value, "", Some(index), tree)?;
        link_json_node(&mut tree.nodes, index, &mut previous, child);
    }
    Ok(())
}

fn append_json_object<'a>(
    values: &'a serde_json::Map<String, serde_json::Value>,
    index: usize,
    tree: &mut AppJsonTree<'a>,
) -> Result<()> {
    let mut previous = None;
    for (key, value) in values {
        let child = append_json_node(value, key, Some(index), tree)?;
        link_json_node(&mut tree.nodes, index, &mut previous, child);
    }
    Ok(())
}

fn link_json_node(
    nodes: &mut [JsonNode<'_>],
    parent: usize,
    previous: &mut Option<usize>,
    child: usize,
) {
    if let Some(previous) = previous.replace(child) {
        nodes[previous].next_sibling = Some(child);
    } else {
        nodes[parent].first_child = Some(child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoded_tree_preserves_topology_and_omits_wire_spans() {
        let source = serde_json::json!({
            "items": [{"text": "東京\nquoted\""}, false],
            "null": null,
        });
        let tree = app_json_tree_without_wire(&source).unwrap();
        assert_eq!(
            tree.nodes
                .iter()
                .map(|node| (
                    node.kind as i64,
                    node.key,
                    node.text,
                    node.parent,
                    node.first_child,
                    node.next_sibling,
                ))
                .collect::<Vec<_>>(),
            [
                (JsonKind::Object as i64, "", "", None, Some(1), None),
                (
                    JsonKind::Array as i64,
                    "items",
                    "",
                    Some(0),
                    Some(2),
                    Some(5)
                ),
                (JsonKind::Object as i64, "", "", Some(1), Some(3), Some(4)),
                (
                    JsonKind::String as i64,
                    "text",
                    "東京\nquoted\"",
                    Some(2),
                    None,
                    None
                ),
                (JsonKind::False as i64, "", "", Some(1), None, None),
                (JsonKind::Null as i64, "null", "", Some(0), None, None),
            ]
        );
        assert!(
            tree.nodes
                .iter()
                .all(|node| node.raw_start == 0 && node.raw_length == 0)
        );
    }

    #[test]
    fn wire_budget_counts_exact_serialized_bytes() {
        let source = serde_json::json!({"items": ["東京\nquoted\"", null, 2.5]});
        let encoded = serde_json::to_vec(&source).unwrap();
        validate_app_json_value(&source).unwrap();
        let mut budget = JsonWireBudget(encoded.len());
        serde_json::to_writer(&mut budget, &source).unwrap();
        assert_eq!(budget.0, 0);
        assert!(serde_json::to_writer(JsonWireBudget(encoded.len() - 1), &source).is_err());
    }
}
