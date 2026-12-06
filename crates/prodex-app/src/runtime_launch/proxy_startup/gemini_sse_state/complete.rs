//! Gemini SSE completion and final-response guardrail helpers.

use super::sse_event;
use super::{
    GEMINI_DEFAULT_MODEL, RuntimeGeminiSseState, gemini_provider_core_response_completed_event,
    gemini_provider_core_stream_response_value,
    gemini_provider_core_text_echoes_internal_instruction,
    runtime_gemini_non_actionable_wait_or_poll_text, runtime_gemini_tool_intent_without_call,
    runtime_gemini_unverified_success_claim,
};

impl RuntimeGeminiSseState {
    fn apply_forced_output_text(&mut self) {
        if let Some(text) = self.forced_output_text.clone() {
            self.output_text = text;
            self.tool_calls.clear();
            self.tool_call_indices_by_id.clear();
        }
    }

    pub(in super::super) fn complete_event(&mut self) -> Option<String> {
        if !super::gemini_provider_core_once_event_should_emit(self.completed, true, false) {
            return None;
        }
        self.apply_forced_output_text();
        let mut events = self.flush_pending_output_text_events();
        events.extend(self.complete_tool_call_events());
        events.extend(self.complete_output_text_item_events());
        events.extend(self.complete_media_item_events());
        events.extend(self.complete_image_generation_item_events());
        let output = self.output_items();
        if self.apply_completion_guardrail(&mut events, output.is_empty()) {
            return Some(events.join(""));
        }
        let model = self.model.as_deref().unwrap_or(GEMINI_DEFAULT_MODEL);
        let response = gemini_provider_core_stream_response_value(
            &self.response_id,
            output,
            Some(model),
            self.usage.clone(),
            self.metadata.clone(),
        );
        let sequence_number = self.next_sequence_number();
        events.push(sse_event(
            "response.completed",
            gemini_provider_core_response_completed_event(
                sequence_number,
                self.created_at,
                &response,
            ),
        ));
        self.store_conversation_snapshot();
        if let Some(recorder) = &self.binding_recorder {
            recorder(self.response_id.clone(), self.tool_call_ids());
        }
        self.completed = true;
        Some(events.join(""))
    }

    fn apply_completion_guardrail(
        &mut self,
        events: &mut Vec<String>,
        output_is_empty: bool,
    ) -> bool {
        let tool_calls_empty = self.tool_calls.is_empty();
        let tool_intent = tool_calls_empty
            .then(|| runtime_gemini_tool_intent_without_call(&self.output_text))
            .flatten();
        let wait_or_poll = tool_calls_empty
            .then(|| runtime_gemini_non_actionable_wait_or_poll_text(&self.output_text))
            .flatten();
        let unverified_success = tool_calls_empty
            && runtime_gemini_unverified_success_claim(
                &self.output_text,
                &self.conversation_messages,
            );
        match super::gemini_provider_core_completion_guardrail_action(
            output_is_empty,
            self.reasoning_content.is_empty(),
            tool_calls_empty,
            tool_intent.is_some(),
            wait_or_poll.is_some(),
            unverified_success,
        ) {
            super::GeminiProviderCoreCompletionGuardrailAction::None => false,
            super::GeminiProviderCoreCompletionGuardrailAction::EmptyResponse => {
                let suffix = self
                    .finish_reason
                    .as_deref()
                    .map(|reason| format!(" finishReason={reason}"))
                    .unwrap_or_default();
                if let Some(event) = self.failed_event(
                    "gemini_empty_response",
                    &format!("Gemini returned no visible response content.{suffix}"),
                ) {
                    events.push(event);
                }
                true
            }
            super::GeminiProviderCoreCompletionGuardrailAction::ToolIntentWithoutCall => {
                let tool_name = tool_intent
                    .expect("kernel tool-intent guardrail requires detected tool intent");
                if let Some(event) = self.failed_event(
                    "gemini_tool_intent_without_call",
                    &format!(
                        "Gemini stopped after announcing a \x60{tool_name}\x60 tool call instead of emitting the tool call."
                    ),
                ) {
                    events.push(event);
                }
                true
            }
            super::GeminiProviderCoreCompletionGuardrailAction::NonActionableWait => {
                let reason =
                    wait_or_poll.expect("kernel wait guardrail requires detected wait narration");
                if let Some(event) = self.failed_event(
                    "gemini_non_actionable_wait_or_poll",
                    &format!(
                        "Gemini stopped with non-actionable wait/poll narration instead of waiting on the running tool session: {reason}."
                    ),
                ) {
                    events.push(event);
                }
                true
            }
            super::GeminiProviderCoreCompletionGuardrailAction::UnverifiedSuccess => {
                if let Some(event) = self.failed_event(
                    "gemini_unverified_success_claim",
                    "Gemini made a success/up-to-date/no-blocker final claim without a clean verification tool result after the relevant action.",
                ) {
                    events.push(event);
                }
                true
            }
        }
    }

    pub(super) fn flush_pending_output_text_events(&mut self) -> Vec<String> {
        if self.pending_output_text.is_empty() {
            return Vec::new();
        }
        let text = std::mem::take(&mut self.pending_output_text);
        if gemini_provider_core_text_echoes_internal_instruction(
            &text,
            &self.internal_instruction_corpus,
        ) {
            Vec::new()
        } else {
            self.observe_output_text(&text)
        }
    }
}
