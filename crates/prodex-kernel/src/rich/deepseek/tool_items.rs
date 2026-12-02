use crate::{
    KernelError,
    json_scan::{output::JsonOutput, root_value_span},
};

use super::{
    super::response_items::{FunctionCallItem, write_custom_tool_call, write_tool_search_call},
    DeepSeekKernelInput, DeepSeekKernelOperation,
};

pub(super) fn write_stream_item(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    use DeepSeekKernelOperation as Operation;

    let call_id = input.call_id.unwrap_or_default();
    let name = input.name.unwrap_or_default();
    let arguments = input.arguments.unwrap_or_default();
    match input.operation {
        Operation::FunctionCallItem | Operation::AddedFunctionCallItem => FunctionCallItem {
            call_id,
            name,
            arguments: (input.operation == Operation::FunctionCallItem).then_some(arguments),
            namespace: input.namespace,
            signature: input.signature,
        }
        .write(output),
        Operation::ToolSearchItem => write_tool_search_call(output, call_id, arguments),
        Operation::CustomToolCallItem => {
            write_custom_tool_call(output, call_id, name, input.input.unwrap_or_default())
        }
        _ => Err(KernelError::InvalidInput),
    }
}

fn response_name(name: &str) -> (Option<&str>, &str) {
    let name = name.trim();
    // Each separator contributes only its first occurrence to the choice.
    ["__", ".", "/"]
        .into_iter()
        .find_map(|separator| {
            let (namespace, local) = name.split_once(separator)?;
            let (namespace, local) = (namespace.trim(), local.trim());
            (!namespace.is_empty() && !local.is_empty()).then_some((Some(namespace), local))
        })
        .unwrap_or((None, name))
}

pub(super) fn write_response_item(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    let (Some(name), Some(arguments)) = (input.name, input.arguments) else {
        return Err(KernelError::InvalidInput);
    };
    if arguments.trim().is_empty() {
        if name == "tool_search" {
            return Err(KernelError::InvalidInput);
        }
    } else if root_value_span(arguments.as_bytes()).is_none() {
        return Err(KernelError::InvalidInput);
    }

    let call_id = input.call_id.unwrap_or("call_0");
    match name {
        "tool_search" => write_tool_search_call(output, call_id, arguments),
        "apply_patch" => write_custom_tool_call(output, call_id, name, arguments),
        _ => {
            let (namespace, name) = response_name(name);
            FunctionCallItem {
                call_id,
                name,
                arguments: Some(arguments),
                namespace,
                signature: input
                    .signature
                    .filter(|signature| !signature.trim().is_empty()),
            }
            .write(output)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::deepseek_kernel;
    use super::*;

    #[test]
    fn response_tool_item_keeps_separator_priority_and_original_text() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::ResponseToolCallItem);
        input.name = Some(" __group__x / run ");
        input.arguments = Some(" { \"x\": 1 } ");
        input.signature = Some("\u{3000}");
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"type":"function_call","call_id":"call_0","name":"run","arguments":" { \"x\": 1 } ","namespace":"__group__x"}"#,
        );

        input.name = Some("path/to.part__ local ");
        input.call_id = Some("");
        input.signature = Some(" sig ");
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"type":"function_call","call_id":"","name":"local","arguments":" { \"x\": 1 } ","namespace":"path/to.part","gemini_thought_signature":" sig "}"#,
        );
    }
}
