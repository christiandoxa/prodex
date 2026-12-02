//! Internal-instruction echo detection.

pub fn gemini_provider_core_internal_instruction_corpus(messages: &[serde_json::Value]) -> String {
    // Serde stays responsible only for borrowed structure acquisition;
    // the shared policy selects system rows, field order and nested text.
    let mut document = crate::json_document::Document::default();
    document.borrowed_array(messages);
    let json = prodex_kernel::json::gemini_value_projection(
        &document.nodes,
        "",
        prodex_kernel::json::GeminiValueOperation::SystemCorpus,
    )
    .expect("the shared policy Gemini instruction corpus projection returned invalid output");
    let corpus: String = serde_json::from_slice(&json)
        .expect("the shared policy Gemini instruction corpus must return a JSON string");
    prodex_kernel::gemini_internal_instruction::normalize_corpus(&corpus)
        .expect("kernel Gemini instruction corpus normalizer returned invalid output")
}

pub fn gemini_provider_core_text_echoes_internal_instruction(
    text: &str,
    internal_instruction_corpus: &str,
) -> bool {
    prodex_kernel::gemini_internal_instruction::text_echoes(text, internal_instruction_corpus)
        .expect("kernel Gemini instruction echo detector returned invalid output")
}
