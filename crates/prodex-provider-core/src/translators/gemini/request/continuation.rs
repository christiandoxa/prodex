//! Request fields and headers carried into Gemini continuation metadata.

use std::collections::BTreeMap;

use serde_json::Value;

pub(crate) fn gemini_continuation_metadata(
    headers: &BTreeMap<String, String>,
    request: &serde_json::Map<String, Value>,
) -> Option<Value> {
    let mut metadata = serde_json::Map::new();
    if let Some(previous_response_id) = request
        .get("previous_response_id")
        .filter(|id| id.is_string())
    {
        metadata.insert("previous_response_id".into(), previous_response_id.clone());
    }
    for key in ["session_id", "x-codex-turn-state"] {
        if let Some(value) = headers.get(key) {
            metadata.insert(key.into(), Value::String(value.clone()));
        }
    }
    (!metadata.is_empty()).then_some(Value::Object(metadata))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn continuation_metadata_filters_and_orders_provider_fields() {
        let headers = BTreeMap::from([
            ("x-codex-turn-state".into(), "state:α\"quoted".into()),
            ("session_id".into(), "".into()),
            ("authorization".into(), "must-not-forward".into()),
        ]);
        let request = json!({
            "previous_response_id": "resp-A\nB",
            "extra": "must-not-forward",
            "input": []
        });
        let metadata = gemini_continuation_metadata(&headers, request.as_object().unwrap());
        assert_eq!(
            metadata,
            Some(json!({
                "x-codex-turn-state": "state:α\"quoted",
                "session_id": "",
                "previous_response_id": "resp-A\nB",
            }))
        );
    }

    #[test]
    fn continuation_metadata_handles_large_unrelated_production_input() {
        let request = json!({
            "input": "x".repeat(5 * 1024 * 1024),
            "previous_response_id": "resp-large",
        });
        assert_eq!(
            gemini_continuation_metadata(&BTreeMap::new(), request.as_object().unwrap()),
            Some(json!({"previous_response_id": "resp-large"})),
        );
    }

    #[test]
    fn continuation_metadata_preserves_absent_and_wrong_type_inputs() {
        let empty = serde_json::Map::new();
        assert_eq!(gemini_continuation_metadata(&BTreeMap::new(), &empty), None);
        let request = json!({"previous_response_id": 3});
        assert_eq!(
            gemini_continuation_metadata(&BTreeMap::new(), request.as_object().unwrap()),
            None,
        );
        let headers = BTreeMap::from([
            ("session_id".into(), "id-Ω".into()),
            ("previous_response_id".into(), "wrong-layer".into()),
            ("X-Codex-Turn-State".into(), "wrong-case".into()),
        ]);
        let request = json!({
            "previous_response_id": null,
            "session_id": "wrong-layer",
            "x-codex-turn-state": "wrong-layer"
        });
        assert_eq!(
            gemini_continuation_metadata(&headers, request.as_object().unwrap()),
            Some(json!({"session_id": "id-Ω"})),
        );
        let request = json!({"previous_response_id": ""});
        assert_eq!(
            gemini_continuation_metadata(&BTreeMap::new(), request.as_object().unwrap()),
            Some(json!({"previous_response_id": ""})),
        );
    }
}
