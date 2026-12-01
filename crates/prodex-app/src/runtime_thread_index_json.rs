use crate::json_boundary::{APP_JSON_MAX_BYTES, validate_app_json_value};
use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};

const DIRTY_MARKER_SCHEMA_VERSION: u64 = 1;

#[derive(serde::Deserialize)]
struct DirtyMarkerBoundary {
    schema_version: Value,
    rollout_path: Value,
}

pub(super) fn dirty_marker_rollout_path(contents: &[u8]) -> Result<Option<String>> {
    let Some(marker) = std::str::from_utf8(contents)
        .ok()
        .and_then(|text| serde_json::from_str::<DirtyMarkerBoundary>(text).ok())
    else {
        return Ok(None);
    };
    // Validate the same two-field projection after Serde rejects duplicate marker fields.
    let mut value = Value::Object(Map::from_iter([
        ("schema_version".to_string(), marker.schema_version),
        ("rollout_path".to_string(), marker.rollout_path),
    ]));
    validate_app_json_value(&value)?;
    if value["schema_version"].as_u64() != Some(DIRTY_MARKER_SCHEMA_VERSION) {
        return Ok(None);
    }
    Ok(match value["rollout_path"].take() {
        Value::String(path) => Some(path),
        _ => None,
    })
}

#[derive(serde::Serialize)]
struct DirtyMarker<'a> {
    schema_version: u64,
    rollout_path: &'a str,
}

pub(super) fn dirty_marker_contents(rollout_path: &str) -> Result<Vec<u8>> {
    if rollout_path.len() > APP_JSON_MAX_BYTES {
        bail!("thread index dirty marker path exceeds the allowed size");
    }
    serde_json::to_vec(&DirtyMarker {
        schema_version: DIRTY_MARKER_SCHEMA_VERSION,
        rollout_path,
    })
    .context("failed to encode thread index dirty marker")
}
