//! Gemini semantic compact request/summary helpers.

use crate::json_document::Document;
use prodex_kernel::rich::{gemini_compact_request_json, gemini_compact_summary_json};
use std::sync::OnceLock;

static GEMINI_PROVIDER_CORE_SEMANTIC_COMPACT_INSTRUCTIONS: OnceLock<String> = OnceLock::new();

/// Instructions used by the Gemini semantic compact request.
pub fn gemini_provider_core_semantic_compact_instructions() -> &'static str {
    GEMINI_PROVIDER_CORE_SEMANTIC_COMPACT_INSTRUCTIONS
        .get_or_init(|| {
            let value = serde_json::json!({"input": []});
            let mut document = Document::default();
            document.push(&value, None, "");
            let raw = std::str::from_utf8(&document.raw).expect("Serde emits UTF-8 JSON");
            let body = gemini_compact_request_json(&document.nodes, raw)
                .expect("kernel Gemini compact request rewrite returned invalid output");
            let value: serde_json::Value = serde_json::from_slice(&body)
                .expect("kernel Gemini compact request rewrite returned invalid JSON");
            value["instructions"]
                .as_str()
                .expect("kernel Gemini compact request rewrite omitted instructions")
                .to_owned()
        })
        .as_str()
}

pub fn gemini_provider_core_semantic_compact_request_body(body: &[u8]) -> Result<Vec<u8>, String> {
    let value = serde_json::from_slice::<serde_json::Value>(body)
        .map_err(|err| format!("failed to parse Gemini compact request JSON: {err}"))?;
    let mut document = Document::default();
    document.push(&value, None, "");
    let raw = std::str::from_utf8(&document.raw)
        .map_err(|err| format!("failed to materialize Gemini compact request JSON: {err}"))?;
    gemini_compact_request_json(&document.nodes, raw)
        .map_err(|err| format!("kernel Gemini compact request rewrite failed: {err:?}"))
}

pub fn gemini_provider_core_semantic_compact_summary(
    value: &serde_json::Value,
    _request_id: u64,
) -> Result<String, String> {
    let mut document = Document::default();
    document.push(value, None, "");
    let Ok(raw) = std::str::from_utf8(&document.raw) else {
        return Err("failed to materialize Gemini compact response JSON".to_string());
    };
    let summary = gemini_compact_summary_json(&document.nodes, raw)
        .map_err(|err| format!("kernel Gemini compact response summary failed: {err:?}"))?;
    let Some(summary) = summary else {
        return Ok(String::new());
    };
    String::from_utf8(summary)
        .map_err(|err| format!("kernel Gemini compact response summary was not UTF-8: {err}"))
}

#[cfg(test)]
mod tests {
    use super::gemini_provider_core_semantic_compact_summary;

    #[test]
    fn gemini_semantic_compact_summary_uses_first_nonblank_format_in_trace_response() {
        let mut value = serde_json::json!({
            "traceId": "trace_test",
            "output_text": "outer summary",
            "response": {
                "choices": [
                    {"message": {"content": "  \u{2003}"}},
                    {"message": {"content": "later choice"}},
                ],
                "output": [
                    {"type": "function_call", "content": "tool output"},
                    {"type": "message", "content": [
                        {"type": "output_text", "text": " résumé "},
                        {"type": "legacy_text", "text": "\u{85}next step\u{3000}"},
                    ]},
                ],
                "candidates": [{"content": {"parts": [{"text": "Gemini summary"}]}}],
                "output_text": "direct summary",
            },
        });
        assert_eq!(
            gemini_provider_core_semantic_compact_summary(&value, 42).unwrap(),
            "résumé\nnext step"
        );
        value["response"]["output"] = serde_json::Value::Null;
        assert_eq!(
            gemini_provider_core_semantic_compact_summary(&value, 42).unwrap(),
            "Gemini summary"
        );
        value["traceId"] = serde_json::Value::Null;
        assert_eq!(
            gemini_provider_core_semantic_compact_summary(&value, 42).unwrap(),
            "outer summary"
        );
    }
}
