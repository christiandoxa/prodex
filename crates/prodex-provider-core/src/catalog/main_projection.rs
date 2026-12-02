use super::RuntimeModelCatalogError;
use serde::Deserialize;
use serde_json::Value;

/// Main-picker metadata in source order.
#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct MainCatalogModel {
    pub id: String,
    pub label: String,
    pub priority: u64,
    pub supported: bool,
    pub hidden: bool,
    pub listed: bool,
    pub efforts: Vec<String>,
    pub aliases: Vec<String>,
    pub default_effort: Option<String>,
}

/// Entries remain in source order, including duplicates and unusable entries.
pub fn project_main_catalog_models(
    entries: &[Value],
) -> Result<Vec<MainCatalogModel>, RuntimeModelCatalogError> {
    let mut models = Vec::new();
    models
        .try_reserve_exact(entries.len())
        .map_err(|_| RuntimeModelCatalogError::Kernel(prodex_kernel::KernelError::Capacity))?;
    for entry in entries {
        let string = |primary, alias| {
            entry
                .get(primary)
                .and_then(Value::as_str)
                .or_else(|| entry.get(alias).and_then(Value::as_str))
                .unwrap_or_default()
                .trim()
        };
        let id = string("slug", "id");
        let label = string("display_name", "displayName");
        let default_effort = string("default_reasoning_level", "default_reasoning_effort");
        models.push(MainCatalogModel {
            id: id.to_owned(),
            label: if label.is_empty() { id } else { label }.to_owned(),
            priority: entry
                .get("priority")
                .and_then(Value::as_u64)
                .unwrap_or(i64::MAX as u64),
            supported: entry.get("supported_in_api").and_then(Value::as_bool) != Some(false),
            hidden: entry.get("hidden").and_then(Value::as_bool) == Some(true),
            listed: entry
                .get("visibility")
                .and_then(Value::as_str)
                .is_none_or(|value| value.eq_ignore_ascii_case("list")),
            efforts: entry
                .get("supported_reasoning_levels")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|level| level.get("effort").and_then(Value::as_str))
                .map(str::to_owned)
                .collect(),
            aliases: entry
                .get("aliases")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect(),
            default_effort: (!default_effort.is_empty()).then(|| default_effort.to_owned()),
        });
    }
    Ok(models)
}

#[cfg(test)]
#[path = "main_projection_tests.rs"]
mod tests;
