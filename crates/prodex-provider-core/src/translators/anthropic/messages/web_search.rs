use super::super::anthropic_wire_value;
use super::json_fragment;
use prodex_kernel::rich::{AnthropicRequestKernelInput, AnthropicRequestKernelOperation};
use serde_json::Value;

pub(super) fn anthropic_web_search_call(block: &Value) -> Result<Value, String> {
    let Some(id) = block.get("id").and_then(Value::as_str) else {
        return Err("Anthropic server_tool_use block must contain id".to_string());
    };
    if block.get("name").and_then(Value::as_str) != Some("web_search") {
        return Err("unsupported Anthropic server tool".to_string());
    }
    let block = json_fragment(block)?;
    let id = json_fragment(&Value::String(id.to_string()))?;
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::WebSearchCall);
    input.id = Some(&id);
    input.content = Some(&block);
    input.choice_kind = 0;
    anthropic_wire_value(input)
}

/// Converts one Anthropic web-search result content block to Responses sources.
pub fn anthropic_web_search_result_sources(block: &Value) -> Result<Vec<Value>, String> {
    let content = json_fragment(block)?;
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::WebSearchResult);
    input.content = Some(&content);
    let sources = anthropic_wire_value(input)?;
    sources
        .as_array()
        .cloned()
        .ok_or_else(|| "Anthropic web-search source kernel returned a non-array".to_string())
}

/// Shapes one live Anthropic web-search call item for Responses output.
pub fn anthropic_web_search_stream_item(
    id: &str,
    input_json: &str,
    sources: &[Value],
    in_progress: bool,
) -> Result<Value, String> {
    let id = json_fragment(&Value::String(id.to_string()))?;
    let sources = json_fragment(&Value::Array(sources.to_vec()))?;
    let mut input =
        AnthropicRequestKernelInput::new(AnthropicRequestKernelOperation::WebSearchCall);
    input.stream = true;
    input.choice_kind = if in_progress { 1 } else { 0 };
    input.id = Some(&id);
    input.input = Some(input_json);
    input.blocks = Some(&sources);
    anthropic_wire_value(input)
}
