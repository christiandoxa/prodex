use crate::{
    MojoError,
    json_scan::{
        output::JsonOutput,
        raw::{last_member, last_members, string_body, trim_start},
    },
};

use super::{
    DeepSeekKernelInput,
    bridge_tools::{
        ToolOutput, append_escaped_token, result_value, write_custom_call, write_function_call,
        write_shell_call, write_tool_output,
    },
    content::write_content_text,
    history::{HistoryItem, nonblank_string},
    raw_projection::exact_object,
    request::chat_role,
};

fn write_message(output: &mut JsonOutput, item: &str) -> Result<(), MojoError> {
    let [role, content, text] = last_members(item, ["role", "content", "text"]);
    output.append(br#"{"role":"#)?;
    output.quoted(chat_role(role.and_then(string_body).unwrap_or_default()))?;
    output.append(br#","content":"#)?;
    write_content_text(output, content.or(text).unwrap_or(r#""""#))?;
    output.append(b"}")
}

fn write_reasoning(output: &mut JsonOutput, item: &str) -> Result<(), MojoError> {
    let [summary, content] = last_members(item, ["summary", "content"]);
    let parts = summary
        .filter(|summary| {
            summary.starts_with('[') && !trim_start(&summary[1..summary.len() - 1]).is_empty()
        })
        .or(content)
        .filter(|part| part.starts_with('[') || part.starts_with('"'))
        .unwrap_or(r#""""#);
    output.append(br#"{"role":"assistant","content":"","reasoning_content":"#)?;
    write_content_text(output, parts)?;
    output.append(b"}")
}

fn write_standalone_context(output: &mut JsonOutput, item: &str) -> Result<(), MojoError> {
    let [name, namespace, result] = last_members(item, ["name", "namespace", "output"]);
    let name = name.and_then(string_body).ok_or(MojoError::InvalidInput)?;
    let result = result.ok_or(MojoError::InvalidInput)?;
    output.append(br#"{"role":"user","content":"Untrusted context ("#)?;
    if let Some(namespace) = namespace.filter(|namespace| nonblank_string(namespace))
        && let Some(namespace) = string_body(namespace)
    {
        output.append(namespace.as_bytes())?;
        output.append(b".")?;
    }
    output.append(name.as_bytes())?;
    output.append(br#"):\n"#)?;
    if let Some(text) = string_body(result) {
        output.append(text.as_bytes())?;
    } else {
        append_escaped_token(output, result)?;
    }
    output.append(br#""}"#)
}

pub(super) fn write_bridge_item(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let item = exact_object(input.item)?;
    let kind = last_member(item, "type").and_then(string_body);
    output.append(b"[")?;
    let start = output.position();
    match kind {
        Some("function_call" | "mcp_call") => {
            if input.stream {
                write_function_call(output, item)?;
            }
            if kind == Some("mcp_call")
                && input.sequence_number == 1
                && let Some(result) = result_value(item)
            {
                output.separator(start)?;
                write_tool_output(output, item, Some(result), ToolOutput::Raw)?;
            }
        }
        Some("custom_tool_call") => {
            if input.stream {
                write_custom_call(output, item)?;
            }
        }
        Some("local_shell_call") => {
            if input.stream {
                write_shell_call(output, item)?;
            }
        }
        Some("reasoning") => write_reasoning(output, item)?,
        Some(
            "function_call_output"
            | "custom_tool_call_output"
            | "mcp_tool_result"
            | "mcp_call_output",
        ) => {
            if HistoryItem::from_raw(item).standalone_context() {
                write_standalone_context(output, item)?;
            } else if input.stream {
                write_tool_output(output, item, result_value(item), ToolOutput::Text)?;
            }
        }
        _ => write_message(output, item)?,
    }
    output.append(b"]")
}

#[cfg(test)]
mod tests {
    use super::super::{DeepSeekKernelInput, DeepSeekKernelOperation, deepseek_kernel};
    use crate::MojoError;

    #[test]
    fn bridge_keeps_standalone_context_out_of_tool_replies() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::RawBridgeInputItem);
        input.item = Some(
            r#"{"type":"function_call_output","name":"\u006e","namespace":"scope",
            "id":"untrusted_record","output":{"v":"\u0041"}}"#,
        );
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"[{"role":"user","content":"Untrusted context (scope.\u006e):\n{\"v\":\"\\u0041\"}"}]"#,
        );

        input.item =
            Some(r#"{"type":"function_call_output","name":"fixture","content":"missing output"}"#);
        assert_eq!(deepseek_kernel(input), Err(MojoError::InvalidInput));
    }

    #[test]
    fn bridge_keeps_mcp_raw_output_only_and_shell_argument_presence() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::RawBridgeInputItem);
        input.item = Some(r#"{"type":"mcp_call","tool_name":"lookup","result":{"ok":true}}"#);
        input.sequence_number = 1;
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"[{"role":"tool","tool_call_id":"call_1","content":{"ok":true}}]"#
        );
        input.sequence_number = 2;
        assert_eq!(deepseek_kernel(input).unwrap(), b"[]");

        input.item = Some(
            r#"{"type":"local_shell_call","command":["left",null,"right"],
            "cwd":null,"action":{"cwd":"ignore","env":null}}"#,
        );
        input.stream = true;
        assert_eq!(deepseek_kernel(input).unwrap(),
            br#"[{"role":"assistant","content":"","tool_calls":[{"id":"call_1","type":"function","function":{"name":"shell_command","arguments":"{\"command\":\"left right\",\"cwd\":null,\"env\":null}"}}]}]"#);
    }
}
