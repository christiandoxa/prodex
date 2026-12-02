//! Serde acquisition for Kernel-owned Gemini conversation guardrails.
use crate::json_document::Document;
use prodex_kernel::gemini_guardrails::{GeminiGuardrailJsonOperation, gemini_guardrail_json};
use serde::de::DeserializeOwned;

pub(super) fn gemini_provider_core_guardrail_projection<T: DeserializeOwned>(
    context: &serde_json::Value,
    operation: GeminiGuardrailJsonOperation,
) -> T {
    let mut document = Document::default();
    document.root(context);
    let raw = std::str::from_utf8(&document.raw).expect("Serde emits UTF-8 JSON");
    let bytes = gemini_guardrail_json(&document.nodes, raw, operation)
        .expect("kernel Gemini conversation guardrail returned invalid output");
    // Decoder failures must not include provider payloads.
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| panic!("kernel Gemini guardrail output violates its typed contract"))
}
