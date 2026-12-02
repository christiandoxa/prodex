//! JSON ownership boundary for compiled Gemini conversation semantics.
use prodex_kernel::json::GeminiContentOperation;

pub(super) fn apply(contents: &mut Vec<serde_json::Value>, operation: GeminiContentOperation) {
    *contents = transform(contents, operation);
}

pub(super) fn transform(
    contents: &[serde_json::Value],
    operation: GeminiContentOperation,
) -> Vec<serde_json::Value> {
    let output = {
        let mut document = crate::json_document::Document::default();
        document.array(contents.iter());
        let raw = std::str::from_utf8(&document.raw).expect("Serde emits UTF-8 JSON");
        prodex_kernel::json::gemini_content_hardening(&document.nodes, raw, operation)
            .expect("the shared policy Gemini content hardening failed")
    };
    // Keep original contents intact until a complete valid result is decoded.
    serde_json::from_slice(&output)
        .expect("the shared policy Gemini content hardening must emit a JSON array")
}
