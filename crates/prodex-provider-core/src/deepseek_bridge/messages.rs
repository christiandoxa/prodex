//! DeepSeek response-message compatibility helpers.
//!
//! Pure message shaping only; transport, retry, and runtime state stay outside provider-core.

mod kernel;

#[cfg(test)]
mod kernel_tests;

use super::deepseek_provider_core_rtk_wrapped_tool_arguments;

pub fn deepseek_provider_core_repair_tool_call_adjacency(messages: &mut Vec<serde_json::Value>) {
    kernel::repair_adjacency(messages)
}

pub fn deepseek_provider_core_normalize_thinking_tool_call_messages(
    messages: &mut [serde_json::Value],
) {
    kernel::normalize_thinking(messages)
}

pub fn deepseek_provider_core_normalize_assistant_tool_call_content(
    message: serde_json::Value,
) -> serde_json::Value {
    kernel::normalize_content(message)
}

pub fn deepseek_provider_core_merge_response_metadata(
    response: &mut serde_json::Value,
    metadata: Option<serde_json::Value>,
) {
    kernel::merge_metadata(response, metadata)
}

pub fn deepseek_provider_core_chat_assistant_messages_from_response_value(
    value: &serde_json::Value,
) -> Vec<serde_json::Value> {
    let source = serde_json::to_string(value).expect("DeepSeek chat response serializes");
    let mut input = prodex_kernel::rich::DeepSeekKernelInput::new(
        prodex_kernel::rich::DeepSeekKernelOperation::ChatAssistantMessages,
    );
    input.response = Some(&source);
    let body = prodex_kernel::rich::deepseek_kernel(input)
        .expect("kernel DeepSeek chat assistant shaping returned invalid output");
    let mut messages: Vec<serde_json::Value> = serde_json::from_slice(&body)
        .expect("kernel DeepSeek chat assistant shaping returned invalid JSON");
    if let Some(message) = messages.first_mut()
        && let Some(tool_calls) = message.get_mut("tool_calls")
    {
        *tool_calls = deepseek_provider_core_rtk_wrapped_chat_tool_calls(tool_calls.clone());
    }
    messages
}

fn deepseek_provider_core_rtk_wrapped_chat_tool_calls(
    mut tool_calls: serde_json::Value,
) -> serde_json::Value {
    let Some(tool_calls_array) = tool_calls.as_array_mut() else {
        return tool_calls;
    };
    for tool_call in tool_calls_array {
        let Some(function) = tool_call
            .get_mut("function")
            .and_then(serde_json::Value::as_object_mut)
        else {
            continue;
        };
        let name = function
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("tool_call")
            .to_string();
        let Some(arguments) = function
            .get("arguments")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
        else {
            continue;
        };
        function.insert(
            "arguments".to_string(),
            serde_json::Value::String(deepseek_provider_core_rtk_wrapped_tool_arguments(
                &name, &arguments,
            )),
        );
    }
    tool_calls
}
