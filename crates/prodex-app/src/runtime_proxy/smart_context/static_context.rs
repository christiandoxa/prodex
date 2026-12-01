use super::*;

pub(super) fn runtime_smart_context_static_prompt_cache_key_from_body(
    body: &[u8],
) -> Option<String> {
    let value = serde_json::from_slice::<serde_json::Value>(body).ok()?;
    let (items, legacy_hash) = runtime_smart_context_static_request_projection(&value);
    if items.is_empty() {
        return None;
    }
    if let Some(hash) = legacy_hash {
        return Some(hash);
    }
    Some(
        runtime_proxy_crate::smart_context_static_context_prompt_cache_fingerprint(items)
            .content_hash,
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RuntimeSmartContextStaticContextObservation {
    pub(super) changed: bool,
    pub(super) state_changed: bool,
    pub(super) prompt_cache_hash: Option<String>,
    pub(super) fingerprints: Vec<runtime_proxy_crate::SmartContextFingerprint>,
}

pub(super) fn runtime_smart_context_static_context_observation(
    value: &serde_json::Value,
    store: &RuntimeSmartContextArtifactStore,
) -> RuntimeSmartContextStaticContextObservation {
    let items = runtime_smart_context_static_context_items(value);
    let (prompt_cache_hash, fingerprints) = if items.is_empty() {
        (None, Vec::new())
    } else {
        let cache =
            runtime_proxy_crate::smart_context_static_context_prompt_cache_fingerprint(items);
        (
            Some(cache.content_hash),
            cache
                .items
                .into_iter()
                .map(|item| runtime_proxy_crate::SmartContextFingerprint {
                    id: item.id_hash,
                    kind: runtime_proxy_crate::SmartContextFingerprintKind::StaticContext,
                    content_hash: item.content_hash,
                    byte_len: item.byte_len,
                })
                .collect(),
        )
    };
    let previous_fingerprints = store.static_context_fingerprints();
    let previous_prompt_cache_hash = store.static_context_prompt_cache_hash().map(str::to_string);
    let fingerprint_changed = runtime_proxy_crate::smart_context_fingerprint_delta(
        previous_fingerprints.clone(),
        fingerprints.clone(),
    )
    .iter()
    .any(|change| {
        !matches!(
            change,
            runtime_proxy_crate::SmartContextFingerprintChange::Unchanged { .. }
        )
    });
    let state_changed =
        previous_fingerprints != fingerprints || previous_prompt_cache_hash != prompt_cache_hash;
    let changed = (store.static_context_prompt_cache_hash().is_some()
        || !previous_fingerprints.is_empty())
        && (fingerprint_changed
            || store.static_context_prompt_cache_hash() != prompt_cache_hash.as_deref());

    RuntimeSmartContextStaticContextObservation {
        changed,
        state_changed,
        prompt_cache_hash,
        fingerprints,
    }
}

fn runtime_smart_context_static_request_projection(
    value: &serde_json::Value,
) -> (
    Vec<runtime_proxy_crate::SmartContextStaticContextItem>,
    Option<String>,
) {
    use prodex_mojo_core::json::smart_context_static_prompt_role;
    use runtime_proxy_crate::SmartContextStaticContextItem;
    use serde_json::Value;

    crate::json_boundary::validate_app_json_value(value)
        .expect("static-prompt request exceeds JSON bounds");
    let mut items = Vec::new();
    let mut legacy_hash = None::<String>;
    let mut append = |id, parts: &[&str]| {
        let marker = match parts {
            [text] => legacy_static_hash(text),
            _ => None,
        };
        if items.is_empty() {
            legacy_hash = marker.map(str::to_owned);
        } else if legacy_hash.as_deref() != marker {
            legacy_hash = None;
        }
        items.push(SmartContextStaticContextItem {
            id,
            text: parts.join("\n"),
        });
    };
    for key in ["instructions", "system", "developer"] {
        if let Some(text) = value
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
        {
            append(key.to_string(), &[text]);
        }
    }
    if let Some(input) = value.get("input").and_then(Value::as_array) {
        for (index, item) in input.iter().enumerate() {
            let Some(role) = item.get("role").and_then(Value::as_str) else {
                continue;
            };
            if !smart_context_static_prompt_role(role)
                .expect("static prompt role exceeds JSON bounds")
            {
                continue;
            }
            let content = item.get("content");
            let direct = content
                .and_then(Value::as_str)
                .or_else(|| item.get("input_text").and_then(Value::as_str));
            let mut parts = Vec::new();
            if let Some(text) = direct {
                if !text.trim().is_empty() {
                    parts.push(text);
                }
            } else if let Some(content) = content {
                collect_static_text_parts(content, &mut parts);
            }
            if !parts.is_empty() {
                append(format!("input[{index}].{role}"), &parts);
            }
        }
    }
    items.sort_by(|left, right| left.id.cmp(&right.id));
    (items, legacy_hash)
}

fn legacy_static_hash(text: &str) -> Option<&str> {
    let text = text.trim();
    text.strip_prefix("psc static ")
        .or_else(|| text.strip_prefix("prodex static context unchanged "))
        .filter(|hash| {
            (hash.starts_with("scpc2:") || hash.starts_with("scpc:"))
                && !hash.chars().any(char::is_whitespace)
        })
}

fn collect_static_text_parts<'a>(value: &'a serde_json::Value, parts: &mut Vec<&'a str>) {
    use serde_json::Value;
    match value {
        Value::String(text) if !text.trim().is_empty() => parts.push(text),
        Value::Array(items) => {
            for item in items {
                collect_static_text_parts(item, parts);
            }
        }
        Value::Object(fields) => {
            for key in ["text", "input_text", "content"] {
                if let Some(value) = fields.get(key) {
                    collect_static_text_parts(value, parts);
                }
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

pub(super) fn runtime_smart_context_static_context_items(
    value: &serde_json::Value,
) -> Vec<runtime_proxy_crate::SmartContextStaticContextItem> {
    runtime_smart_context_static_request_projection(value).0
}

#[cfg(test)]
#[path = "static_context_projection_tests.rs"]
mod tests;
