use super::deepseek_rewrite::RuntimeDeepSeekConversationStore;
use super::provider_sse_reader::{
    RuntimeProviderSseJsonReader, RuntimeProviderSseJsonState, RuntimeProviderSseObserver,
};
use prodex_provider_core::gemini_provider_core_normalized_response_value;
use std::io::Read;
use std::sync::Arc;

#[path = "gemini_sse_state.rs"]
mod gemini_sse_state;

use gemini_sse_state::RuntimeGeminiSseState;

pub(super) type RuntimeGeminiBindingRecorder = Arc<dyn Fn(String, Vec<String>) + Send + Sync>;

pub(super) fn runtime_gemini_generate_sse_reader(
    reader: impl Read,
    conversation_messages: Vec<serde_json::Value>,
    conversations: RuntimeDeepSeekConversationStore,
    binding_recorder: Option<RuntimeGeminiBindingRecorder>,
    observer: Option<RuntimeProviderSseObserver>,
) -> impl Read {
    RuntimeProviderSseJsonReader::new_with_observer(
        reader,
        RuntimeGeminiSseState::new(conversation_messages, conversations, binding_recorder),
        observer,
    )
}

impl RuntimeProviderSseJsonState for RuntimeGeminiSseState {
    fn eof(&self) -> bool {
        self.eof
    }

    fn set_eof(&mut self, eof: bool) {
        self.eof = eof;
    }

    fn observe_value(&mut self, value: &serde_json::Value) -> Vec<String> {
        let value = gemini_provider_core_normalized_response_value(value);
        self.observe_generate_chunk(&value)
    }

    fn complete_event(&mut self) -> Option<String> {
        RuntimeGeminiSseState::complete_event(self)
    }

    fn failed_event(&mut self, code: &str, message: &str) -> Option<String> {
        RuntimeGeminiSseState::failed_event(self, code, message)
    }
}

#[cfg(test)]
#[path = "gemini_sse_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "gemini_sse_exact_output_tests.rs"]
mod exact_output_tests;

#[cfg(test)]
#[path = "gemini_sse_guardrail_tests.rs"]
mod guardrail_tests;

#[cfg(test)]
#[path = "gemini_sse_media_tests.rs"]
mod media_tests;

#[cfg(test)]
#[path = "gemini_sse_status_tests.rs"]
mod status_tests;
