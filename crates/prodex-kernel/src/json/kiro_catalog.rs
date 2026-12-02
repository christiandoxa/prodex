use super::tree::{JsonTree, unsigned};
use super::{JsonKind, JsonNode};
use crate::KernelError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KiroModelCatalogModel {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub context_window_tokens: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KiroModelCatalogPlan {
    Ready {
        input_count: usize,
        models: Vec<KiroModelCatalogModel>,
    },
    MissingModelsArray,
    TooManyModels {
        input_count: usize,
    },
    NoUsableModels,
}

const MODEL_ARRAY_KEYS: [&str; 4] = [
    "availableModels",
    "available_models",
    "supportedModels",
    "supported_models",
];

fn model_array(tree: &JsonTree<'_>, object: usize, keys: &[&str]) -> Option<usize> {
    keys.iter().find_map(|&key| {
        let index = tree.field(object, &[key])?;
        (matches!(tree.nodes[index].kind, JsonKind::Array) && tree.children(index).next().is_some())
            .then_some(index)
    })
}

fn models(tree: &JsonTree<'_>) -> Option<usize> {
    match tree.nodes[0].kind {
        JsonKind::Array => Some(0),
        JsonKind::Object => model_array(tree, 0, &["models"])
            .or_else(|| model_array(tree, 0, &MODEL_ARRAY_KEYS))
            .or_else(|| {
                let nested = tree.field(0, &["models"])?;
                model_array(tree, nested, &MODEL_ARRAY_KEYS)
            }),
        _ => None,
    }
}

fn field_text<'a>(tree: &JsonTree<'a>, item: usize, key: &str) -> Option<&'a str> {
    let field = &tree.nodes[tree.field(item, &[key])?];
    matches!(field.kind, JsonKind::String).then_some(field.text)
}

fn first_nonblank<'a>(tree: &JsonTree<'a>, item: usize, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|&key| {
        field_text(tree, item, key)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    })
}

/// Select and normalize Kiro model entries from a Serde-built JSON tree.
///
/// The catalog keeps source order and counts all entries toward the bound.
pub fn kiro_model_catalog_plan(
    nodes: &[JsonNode<'_>],
    raw: &str,
    max_entries: usize,
) -> Result<KiroModelCatalogPlan, KernelError> {
    if max_entries == 0 {
        return Err(KernelError::InvalidInput);
    }
    let tree = JsonTree::new(nodes, raw)?;
    // The former catalog record occupied 80 bytes. These bounds always returned Capacity.
    if max_entries > isize::MAX as usize / 80 {
        return Err(KernelError::Capacity);
    }
    let Some(array) = models(&tree) else {
        return Ok(KiroModelCatalogPlan::MissingModelsArray);
    };
    let entries = tree.children(array);
    let input_count = entries.clone().take(max_entries + 1).count();
    if input_count > max_entries {
        return Ok(KiroModelCatalogPlan::TooManyModels { input_count });
    }

    let mut models = Vec::new();
    models
        .try_reserve_exact(input_count)
        .map_err(|_| KernelError::Capacity)?;
    for item in entries {
        let Some(id) = first_nonblank(&tree, item, &["id", "model_id", "modelId", "slug", "model"])
        else {
            continue;
        };
        let name = first_nonblank(&tree, item, &["name", "model_name", "modelName"]).unwrap_or(id);
        let context_window_tokens = ["context_window_tokens", "contextWindowTokens"]
            .into_iter()
            .find_map(|key| unsigned(&tree, tree.field(item, &[key])).filter(|&value| value > 0));
        models.push(KiroModelCatalogModel {
            id: id.to_owned(),
            name: name.to_owned(),
            description: field_text(&tree, item, "description").map(str::to_owned),
            context_window_tokens,
        });
    }
    if models.is_empty() {
        return Ok(KiroModelCatalogPlan::NoUsableModels);
    }
    Ok(KiroModelCatalogPlan::Ready {
        input_count,
        models,
    })
}
