use super::deepseek_rewrite::RuntimeDeepSeekConversationStore;
use super::deepseek_sse::RuntimeDeepSeekSseState;
use super::provider_bridge::RuntimeProviderBridgeKind;
use super::provider_sse_events::runtime_provider_sse_event as sse_event;
use super::provider_sse_reader::{RuntimeProviderSseJsonReader, RuntimeProviderSseJsonState};
use prodex_kernel::anthropic_stream_policy::{
    AnthropicStreamAction, AnthropicStreamFacts, AnthropicWebSearchEntry, anthropic_stream_action,
    anthropic_stream_finish_reason, anthropic_web_search_completion_plan,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};

pub(super) struct RuntimeAnthropicMessagesSseReader<R: Read> {
    inner: RuntimeProviderSseJsonReader<R, RuntimeAnthropicMessagesSseState>,
}

impl<R: Read> RuntimeAnthropicMessagesSseReader<R> {
    #[cfg(test)]
    pub(super) fn new(
        reader: R,
        request_id: u64,
        conversation_messages: Vec<Value>,
        response_metadata: Option<Value>,
        conversations: RuntimeDeepSeekConversationStore,
    ) -> Self {
        Self::new_with_provider(
            reader,
            RuntimeProviderBridgeKind::Anthropic,
            request_id,
            conversation_messages,
            response_metadata,
            conversations,
        )
    }

    pub(super) fn new_with_provider(
        reader: R,
        provider_kind: RuntimeProviderBridgeKind,
        request_id: u64,
        conversation_messages: Vec<Value>,
        response_metadata: Option<Value>,
        conversations: RuntimeDeepSeekConversationStore,
    ) -> Self {
        Self {
            inner: RuntimeProviderSseJsonReader::new_with_observer(
                reader,
                RuntimeAnthropicMessagesSseState {
                    inner: RuntimeDeepSeekSseState::new_with_provider(
                        provider_kind,
                        request_id,
                        conversation_messages,
                        response_metadata,
                        conversations,
                    ),
                    input_tokens: 0,
                    output_tokens: 0,
                    web_searches: BTreeMap::new(),
                    ignored_blocks: BTreeSet::new(),
                },
                None,
            ),
        }
    }
}

impl<R: Read> Read for RuntimeAnthropicMessagesSseReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

struct RuntimeAnthropicMessagesSseState {
    inner: RuntimeDeepSeekSseState,
    input_tokens: u64,
    output_tokens: u64,
    web_searches: BTreeMap<u64, RuntimeAnthropicWebSearch>,
    ignored_blocks: BTreeSet<u64>,
}

struct RuntimeAnthropicWebSearch {
    id: String,
    input_json: String,
    sources: Vec<Value>,
    done: bool,
}

impl RuntimeProviderSseJsonState for RuntimeAnthropicMessagesSseState {
    fn eof(&self) -> bool {
        self.inner.eof
    }

    fn set_eof(&mut self, eof: bool) {
        self.inner.eof = eof;
    }

    fn observe_value(&mut self, value: &Value) -> Vec<String> {
        use AnthropicStreamAction::*;
        let block = value.get("content_block");
        let index = value.get("index").and_then(Value::as_u64).unwrap_or(0);
        let action = match anthropic_stream_action(AnthropicStreamFacts {
            event_type: value.get("type").and_then(Value::as_str),
            block_present: block.is_some(),
            block_type: block
                .and_then(|value| value.get("type"))
                .and_then(Value::as_str),
            block_name: block
                .and_then(|value| value.get("name"))
                .and_then(Value::as_str),
            delta_type: value.pointer("/delta/type").and_then(Value::as_str),
            ignored_block: self.ignored_blocks.contains(&index),
            active_web_search: self.web_searches.contains_key(&index),
        }) {
            Ok(action) => action,
            Err(_) => {
                return self.failed(
                    "invalid_anthropic_stream",
                    "The shared policy Anthropic stream event policy failed",
                );
            }
        };
        match action {
            MessageStart => {
                let usage = self.observe_usage(value.pointer("/message/usage"));
                self.inner.observe_chat_chunk(&json!({
                    "id": value.pointer("/message/id"),
                    "model": value.pointer("/message/model"),
                    "choices": [{"delta": {"role": "assistant"}, "finish_reason": null}],
                    "usage": usage,
                }))
            }
            MissingBlock => self.failed("invalid_anthropic_stream", "content block is missing"),
            MissingBlockType => {
                self.failed("invalid_anthropic_stream", "content block type is missing")
            }
            StartToolUse => self.inner.observe_chat_chunk(&json!({
                "choices": [{
                    "delta": {"tool_calls": [{
                        "index": index,
                        "id": block.and_then(|value| value.get("id")),
                        "type": "function",
                        "function": {
                            "name": block.and_then(|value| value.get("name")),
                            "arguments": "",
                        },
                    }]},
                    "finish_reason": null,
                }]
            })),
            StartWebSearch => {
                self.start_web_search(index, block.expect("Kernel-validated Anthropic block"))
            }
            WebSearchResult => {
                self.ignored_blocks.insert(index);
                self.finish_web_search_result(block.expect("Kernel-validated Anthropic block"))
            }
            DeltaText => self.inner.observe_chat_chunk(&json!({
                "choices": [{
                    "delta": {"content": value.pointer("/delta/text")},
                    "finish_reason": null,
                }]
            })),
            DeltaArguments => self.inner.observe_chat_chunk(&json!({
                "choices": [{
                    "delta": {"tool_calls": [{
                        "index": index,
                        "function": {"arguments": value.pointer("/delta/partial_json")},
                    }]},
                    "finish_reason": null,
                }]
            })),
            DeltaThinking => self.inner.observe_reasoning_delta(
                value,
                value
                    .pointer("/delta/thinking")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            ),
            DeltaSearchInput => {
                if let Some(text) = value.pointer("/delta/partial_json").and_then(Value::as_str)
                    && let Some(search) = self.web_searches.get_mut(&index)
                {
                    search.input_json.push_str(text);
                }
                Vec::new()
            }
            MissingDeltaType => {
                self.failed("invalid_anthropic_stream", "content delta type is missing")
            }
            MessageDelta => {
                let reason = match anthropic_stream_finish_reason(
                    value.pointer("/delta/stop_reason").and_then(Value::as_str),
                ) {
                    Ok(reason) => reason,
                    Err(_) => {
                        return self.failed(
                            "invalid_anthropic_stream",
                            "The shared policy Anthropic stop reason policy failed",
                        );
                    }
                };
                let usage = self.observe_usage(value.get("usage"));
                self.inner.observe_chat_chunk(&json!({
                    "choices": [{"delta": {}, "finish_reason": reason}],
                    "usage": usage,
                }))
            }
            MessageStop => {
                self.inner.eof = true;
                let mut events = self.complete_web_searches();
                events.extend(self.inner.complete_event());
                events
            }
            Error => {
                self.inner.eof = true;
                self.failed(
                    value
                        .pointer("/error/type")
                        .and_then(Value::as_str)
                        .unwrap_or("anthropic_stream_error"),
                    value
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .unwrap_or("Anthropic stream failed"),
                )
            }
            BlockStop => {
                if let Some(index) = value.get("index").and_then(Value::as_u64) {
                    self.ignored_blocks.remove(&index);
                }
                Vec::new()
            }
            Ignore => Vec::new(),
        }
    }

    fn complete_event(&mut self) -> Option<String> {
        self.inner.complete_event()
    }

    fn failed_event(&mut self, code: &str, message: &str) -> Option<String> {
        self.inner.failed_event(code, message)
    }
}

impl RuntimeAnthropicMessagesSseState {
    fn start_web_search(&mut self, index: u64, block: &Value) -> Vec<String> {
        let id = block
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("web_search_{index}"));
        let input_json = block
            .get("input")
            .filter(|input| input.as_object().is_some_and(|input| !input.is_empty()))
            .and_then(|input| serde_json::to_string(input).ok())
            .unwrap_or_default();
        let search = RuntimeAnthropicWebSearch {
            id,
            input_json,
            sources: Vec::new(),
            done: false,
        };
        let item = match anthropic_web_search_stream_item(&search, true) {
            Ok(item) => item,
            Err(reason) => return self.failed("invalid_anthropic_stream", &reason),
        };
        self.web_searches.insert(index, search);
        let sequence_number = self.inner.next_sequence_number();
        vec![sse_event(
            "response.output_item.added",
            json!({
                "type": "response.output_item.added",
                "sequence_number": sequence_number,
                "output_index": index,
                "item": item,
            }),
        )]
    }

    fn planned_web_search_completions(
        &self,
        target: Option<&str>,
    ) -> Result<Vec<(u64, bool)>, prodex_kernel::KernelError> {
        let indexed = self.web_searches.iter().collect::<Vec<_>>();
        let entries = indexed
            .iter()
            .map(|(_, search)| AnthropicWebSearchEntry {
                id: search.id.as_str(),
                done: search.done,
            })
            .collect::<Vec<_>>();
        let chosen = anthropic_web_search_completion_plan(&entries, target)?;
        chosen
            .into_iter()
            .map(|choice| {
                indexed
                    .get(choice.position)
                    .map(|(index, _)| (**index, choice.emit))
                    .ok_or(prodex_kernel::KernelError::InvalidOutput)
            })
            .collect()
    }

    fn finish_web_search_result(&mut self, block: &Value) -> Vec<String> {
        let Some(tool_use_id) = block.get("tool_use_id").and_then(Value::as_str) else {
            return Vec::new();
        };
        let plan = match self.planned_web_search_completions(Some(tool_use_id)) {
            Ok(plan) => plan,
            Err(_) => {
                return self.failed(
                    "invalid_anthropic_stream",
                    "The shared policy web-search result selection failed",
                );
            }
        };
        let Some((index, emit)) = plan.into_iter().next() else {
            return Vec::new();
        };
        let sources = match prodex_provider_core::anthropic_web_search_result_sources(block) {
            Ok(sources) => sources,
            Err(reason) => return self.failed("invalid_anthropic_stream", &reason),
        };
        if let Some(search) = self.web_searches.get_mut(&index) {
            search.sources = sources;
        }
        if emit {
            self.complete_web_search(index).into_iter().collect()
        } else {
            Vec::new()
        }
    }

    fn complete_web_searches(&mut self) -> Vec<String> {
        let planned = match self.planned_web_search_completions(None) {
            Ok(plan) => plan,
            Err(_) => {
                return self.failed(
                    "invalid_anthropic_stream",
                    "The shared policy web-search completion planning failed",
                );
            }
        };
        planned
            .into_iter()
            .filter_map(|(index, _)| self.complete_web_search(index))
            .collect()
    }

    fn complete_web_search(&mut self, index: u64) -> Option<String> {
        let item = {
            let search = self.web_searches.get_mut(&index)?;
            // The compiled plan excludes already-completed search indexes;
            // no Rust fallback or duplicate completion state gate is needed.
            search.done = true;
            match anthropic_web_search_stream_item(search, false) {
                Ok(item) => item,
                Err(reason) => {
                    self.inner.eof = true;
                    return self.inner.failed_event("invalid_anthropic_stream", &reason);
                }
            }
        };
        self.inner.record_external_output_item(item.clone());
        let sequence_number = self.inner.next_sequence_number();
        Some(sse_event(
            "response.output_item.done",
            json!({
                "type": "response.output_item.done",
                "sequence_number": sequence_number,
                "output_index": index,
                "item": item,
            }),
        ))
    }

    fn failed(&mut self, code: &str, message: &str) -> Vec<String> {
        self.inner.failed_event(code, message).into_iter().collect()
    }

    fn observe_usage(&mut self, usage: Option<&Value>) -> Value {
        if let Some(input_tokens) = usage
            .and_then(|usage| usage.get("input_tokens"))
            .and_then(Value::as_u64)
        {
            self.input_tokens = input_tokens;
        }
        if let Some(output_tokens) = usage
            .and_then(|usage| usage.get("output_tokens"))
            .and_then(Value::as_u64)
        {
            self.output_tokens = output_tokens;
        }
        anthropic_chat_usage(self.input_tokens, self.output_tokens)
    }
}

fn anthropic_web_search_stream_item(
    search: &RuntimeAnthropicWebSearch,
    in_progress: bool,
) -> Result<Value, String> {
    prodex_provider_core::anthropic_web_search_stream_item(
        &search.id,
        &search.input_json,
        &search.sources,
        in_progress,
    )
}

fn anthropic_chat_usage(input: u64, output: u64) -> Value {
    json!({
        "prompt_tokens": input,
        "completion_tokens": output,
        "total_tokens": input.saturating_add(output),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn render(stream: &str) -> String {
        let mut output = String::new();
        RuntimeAnthropicMessagesSseReader::new(
            stream.as_bytes(),
            7,
            Vec::new(),
            None,
            Default::default(),
        )
        .read_to_string(&mut output)
        .unwrap();
        output
    }

    fn data_values(output: &str) -> Vec<Value> {
        output
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .filter_map(|data| serde_json::from_str(data).ok())
            .collect()
    }

    #[test]
    fn compiled_anthropic_stream_policy_preserves_unknown_and_malformed_events() {
        let fixture = concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_extra\"}}\n\n",
            "data: {\"type\":\"ping\"}\n\n",
            "data: {\"type\":\"next_protocol_event\",\"payload\":\"opaque\"}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"future_tool\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hello\"}}\n\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        );
        let output = render(fixture);
        let events = data_values(&output);
        assert!(
            events.iter().any(|value| {
                value["type"] == "response.output_text.delta" && value["delta"] == "hello"
            }),
            "{output}"
        );
        assert_eq!(
            events
                .iter()
                .filter(|value| value["type"] == "response.completed")
                .count(),
            1
        );
        assert!(!output.contains("response.failed"), "{output}");

        for (fragment, reason) in [
            (
                r#"{"type":"content_block_start","index":0}"#,
                "content block is missing",
            ),
            (
                r#"{"type":"content_block_start","index":0,"content_block":{}}"#,
                "content block type is missing",
            ),
            (
                r#"{"type":"content_block_delta","index":0,"delta":{}}"#,
                "content delta type is missing",
            ),
        ] {
            let output = render(&format!("data: {fragment}\n\n"));
            assert!(output.contains("response.failed"), "{output}");
            assert!(output.contains(reason), "{output}");
        }
    }

    #[test]
    fn compiled_anthropic_stream_policy_keeps_search_deltas_private_and_clears_ignored_index() {
        let output = render(concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_search_delta\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":3,\"content_block\":{\"type\":\"server_tool_use\",\"name\":\"web_search\",\"id\":\"srv_search\",\"input\":{}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":3,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"query\\\":\\\"distributed\\\"}\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":3,\"delta\":{\"type\":\"text_delta\",\"text\":\"invisible\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":5,\"content_block\":{\"type\":\"web_search_tool_result\",\"tool_use_id\":\"srv_search\",\"content\":[]}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":5,\"delta\":{}}\n\n",
            "data: {\"type\":\"content_block_stop\",\"index\":5}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":5,\"delta\":{\"type\":\"text_delta\",\"text\":\"visible after stop\"}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        ));
        let events = data_values(&output);
        assert!(!output.contains("invisible"), "{output}");
        assert!(output.contains("visible after stop"), "{output}");
        assert!(
            events.iter().any(|item| {
                item["type"] == "response.output_item.done"
                    && item["item"]["action"]["queries"][0] == "distributed"
            }),
            "{output}"
        );
        assert_eq!(
            events
                .iter()
                .filter(|item| item["type"] == "response.completed")
                .count(),
            1
        );
    }

    #[test]
    fn native_anthropic_stream_tolerates_ping_and_translates_text() {
        let output = render(concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_test\",\"model\":\"claude-sonnet-4-6\",\"usage\":{\"input_tokens\":2,\"output_tokens\":0}}}\n\n",
            "event: ping\ndata: {\"type\":\"ping\"}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hello\"}}\n\n",
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":1}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        ));
        assert!(output.contains("response.created"), "{output}");
        assert!(output.contains("response.output_text.delta"), "{output}");
        assert!(output.contains("hello"), "{output}");
        assert!(output.contains("response.completed"), "{output}");
        assert!(output.contains("\"input_tokens\":2"), "{output}");
        assert!(output.contains("\"output_tokens\":1"), "{output}");
        assert!(output.contains("\"total_tokens\":3"), "{output}");
    }

    #[test]
    fn native_anthropic_stream_rejects_premature_eof() {
        let output = render(
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_eof\",\"model\":\"claude-sonnet-4-6\"}}\n\n",
        );

        assert!(output.contains("event: response.failed"), "{output}");
        assert!(!output.contains("event: response.completed"), "{output}");
    }

    #[test]
    fn native_anthropic_stream_accumulates_tool_input_json() {
        let output = render(concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_tool\",\"model\":\"claude-sonnet-4-6\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"call_test\",\"name\":\"read_file\",\"input\":{}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"/tmp/test\\\"}\"}}\n\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":4}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        ));
        assert!(output.contains("response.output_item.added"), "{output}");
        assert!(output.contains("call_test"), "{output}");
        assert!(output.contains("response.output_item.done"), "{output}");
        assert!(output.contains("/tmp/test"), "{output}");
    }

    #[test]
    fn native_anthropic_stream_emits_each_tool_input_fragment_once() {
        let output = render(concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_tool_fragments\",\"model\":\"claude-sonnet-4-6\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"call_fragments\",\"name\":\"read_file\",\"input\":{}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"text\\\":\\\"é\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"}\"}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        ));

        let events = data_values(&output);
        // Anthropic block index 2 is not a Responses output-array index. The
        // single translated item occupies slot 0 in added/delta/done/completed.
        let added = events
            .iter()
            .find(|event| event["type"] == "response.output_item.added")
            .unwrap();
        let done = events
            .iter()
            .find(|event| event["type"] == "response.output_item.done")
            .unwrap();
        assert_eq!(added["output_index"], 0);
        assert_eq!(done["output_index"], 0);
        assert_eq!(added["item"]["id"], done["item"]["id"]);
        assert_eq!(
            events.last().unwrap()["response"]["output"][0]["call_id"],
            "call_fragments"
        );
        let deltas = events
            .into_iter()
            .filter(|value| value["type"] == "response.function_call_arguments.delta")
            .collect::<Vec<_>>();
        assert_eq!(
            deltas
                .iter()
                .map(|value| (
                    value["call_id"].as_str().unwrap(),
                    value["output_index"].as_u64().unwrap(),
                    value["delta"].as_str().unwrap(),
                ))
                .collect::<Vec<_>>(),
            vec![
                ("call_fragments", 0, "{"),
                ("call_fragments", 0, "\"text\":\"é"),
                ("call_fragments", 0, "\"}")
            ]
        );
        assert!(
            output.contains("\"arguments\":\"{\\\"text\\\":\\\"é\\\"}\""),
            "{output}"
        );
    }

    #[test]
    fn compiled_anthropic_web_search_completion_keeps_first_index_and_never_emits_twice() {
        let output = render(concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_order\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":5,\"content_block\":{\"type\":\"server_tool_use\",\"name\":\"web_search\",\"id\":\"duplicate\",\"input\":{}}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"server_tool_use\",\"name\":\"web_search\",\"id\":\"duplicate\",\"input\":{}}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":7,\"content_block\":{\"type\":\"web_search_tool_result\",\"tool_use_id\":\"unmatched\",\"content\":[]}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":8,\"content_block\":{\"type\":\"web_search_tool_result\",\"tool_use_id\":\"duplicate\",\"content\":[]}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":9,\"content_block\":{\"type\":\"web_search_tool_result\",\"tool_use_id\":\"duplicate\",\"content\":[]}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        ));
        let items = data_values(&output)
            .into_iter()
            .filter(|event| {
                event["type"] == "response.output_item.done"
                    && event["item"]["type"] == "web_search_call"
            })
            .collect::<Vec<_>>();
        assert_eq!(items.len(), 2, "{output}");
        assert_eq!(items[0]["output_index"], 2, "{output}");
        assert_eq!(items[1]["output_index"], 5, "{output}");
        assert!(items.iter().all(|event| event["item"]["id"] == "duplicate"));
        assert!(!output.contains("response.failed"), "{output}");
    }

    #[test]
    fn compiled_anthropic_web_search_completion_finalizes_unanswered_searches_in_index_order() {
        let output = render(concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_pending\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":9,\"content_block\":{\"type\":\"server_tool_use\",\"name\":\"web_search\",\"id\":\"later\",\"input\":{}}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":3,\"content_block\":{\"type\":\"server_tool_use\",\"name\":\"web_search\",\"id\":\"earlier\",\"input\":{}}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        ));
        let items = data_values(&output)
            .into_iter()
            .filter(|event| {
                event["type"] == "response.output_item.done"
                    && event["item"]["type"] == "web_search_call"
            })
            .collect::<Vec<_>>();
        assert_eq!(items.len(), 2, "{output}");
        assert_eq!(items[0]["output_index"], 3);
        assert_eq!(items[1]["output_index"], 9);
        assert!(!output.contains("response.failed"), "{output}");
    }

    #[test]
    fn native_anthropic_stream_preserves_web_search_call_and_sources() {
        let output = render(concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_search\",\"model\":\"deepseek-chat\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"server_tool_use\",\"id\":\"srv_1\",\"name\":\"web_search\",\"input\":{}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"query\\\":\\\"current release\\\"}\"}}\n\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"web_search_tool_result\",\"tool_use_id\":\"srv_1\",\"content\":[{\"type\":\"web_search_result\",\"url\":\"https://example.com/release\",\"title\":\"Release\"}]}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"text_delta\",\"text\":\"Found it.\"}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        ));
        let events = data_values(&output);
        let added = events
            .iter()
            .find(|value| value["type"] == "response.output_item.added")
            .expect("added web search item");
        assert_eq!(
            added["item"],
            json!({
                "type": "web_search_call",
                "id": "srv_1",
                "status": "in_progress",
                "action": {"type": "search", "queries": [], "sources": []},
            })
        );
        let completed = events
            .iter()
            .find(|value| value["type"] == "response.output_item.done")
            .expect("completed web search item");
        assert_eq!(
            completed["item"],
            json!({
                "type": "web_search_call",
                "id": "srv_1",
                "status": "completed",
                "action": {
                    "type": "search",
                    "queries": ["current release"],
                    "sources": [{"type": "url", "url": "https://example.com/release", "title": "Release"}],
                },
            })
        );
        assert!(output.contains("Found it."), "{output}");
    }

    #[test]
    fn native_anthropic_stream_keeps_invalid_search_fragments_as_empty_queries() {
        let output = render(concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_search_invalid\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"server_tool_use\",\"id\":\"srv_invalid\",\"name\":\"web_search\",\"input\":{}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"query\\\":\\\"unfinished\"}}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        ));
        let completed = data_values(&output)
            .into_iter()
            .find(|value| value["type"] == "response.output_item.done")
            .expect("completed web search item");

        assert_eq!(completed["item"]["action"]["queries"], json!([]));
    }

    #[test]
    fn native_anthropic_stream_emits_live_reasoning_events() {
        let output = render(concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_reason\",\"model\":\"claude-sonnet-4-6\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"considering\"}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        ));

        let delta = output
            .find("response.reasoning_summary_text.delta")
            .unwrap();
        let completed = output.find("response.completed").unwrap();
        assert!(delta < completed, "{output}");
        assert!(
            output.contains("response.reasoning_summary_text.done"),
            "{output}"
        );
    }
}
