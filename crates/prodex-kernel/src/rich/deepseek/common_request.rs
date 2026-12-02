use crate::{
    KernelError,
    json_scan::{
        output::JsonOutput,
        raw::{array_entries, last_member, last_members, string_body},
    },
};

use super::{
    DeepSeekKernelInput,
    bridge_tools::{
        ToolOutput, projected_call_id, result_value, write_custom_call, write_function_call,
        write_message_tool_calls, write_shell_call, write_tool_output,
    },
    content::write_text_or_empty,
    history::nonblank_string,
    raw_projection::{append_members, exact_object},
    request::ProviderReasoning,
};

pub(super) struct RequestFields<'a> {
    pub(super) model: Option<&'a str>,
    pub(super) user_id: Option<&'a str>,
    pub(super) instructions: Option<&'a str>,
    pub(super) json_object: bool,
    pub(super) reasoning: Option<ProviderReasoning>,
}

fn model_name(model: &str) -> &str {
    let model = model.trim();
    if let Some(components) = model.strip_prefix("combo:") {
        return components
            .split([',', ';', '|', '>'])
            .map(str::trim)
            .find(|part| !part.is_empty())
            .unwrap_or(model);
    }
    if model.eq_ignore_ascii_case("auto") || model.eq_ignore_ascii_case("pro") {
        "deepseek-v4-pro"
    } else if model.eq_ignore_ascii_case("flash") {
        "deepseek-flash"
    } else {
        model
    }
}

fn write_input_message(output: &mut JsonOutput, item: &str) -> Result<(), KernelError> {
    let [role, content, text, calls] =
        last_members(item, ["role", "content", "text", "tool_calls"]);
    let role = role
        .filter(|role| string_body(role).is_some())
        .unwrap_or(r#""user""#);
    output.append(br#"{"role":"#)?;
    output.append(role.as_bytes())?;
    output.append(br#","content":"#)?;
    write_text_or_empty(output, content.or(text))?;
    if role == r#""tool""#
        && let Some(id) = projected_call_id(item)
    {
        output.append(br#","tool_call_id":"#)?;
        output.append(id.as_bytes())?;
    }
    if let Some(calls) = calls.filter(|calls| calls.starts_with('[')) {
        write_message_tool_calls(output, calls)?;
    }
    output.append(b"}")
}

fn write_input_items(
    output: &mut JsonOutput,
    items: &str,
    start: usize,
) -> Result<(), KernelError> {
    for item in array_entries(items, 0)? {
        let item = item?;
        let kind = last_member(item, "type").and_then(string_body);
        output.separator(start)?;
        match kind {
            Some("function_call" | "mcp_call") => {
                write_function_call(output, item)?;
                if kind == Some("mcp_call")
                    && let Some(result) = result_value(item)
                {
                    output.separator(start)?;
                    write_tool_output(output, item, Some(result), ToolOutput::Raw)?;
                }
            }
            Some("custom_tool_call") => write_custom_call(output, item)?,
            Some("local_shell_call") => write_shell_call(output, item)?,
            Some(
                "function_call_output"
                | "custom_tool_call_output"
                | "mcp_tool_result"
                | "mcp_call_output",
            ) => {
                write_tool_output(output, item, result_value(item), ToolOutput::Text)?;
            }
            _ => write_input_message(output, item)?,
        }
    }
    Ok(())
}

fn write_messages(
    output: &mut JsonOutput,
    messages: Option<&str>,
    input: Option<&str>,
    instructions: Option<&str>,
) -> Result<(), KernelError> {
    output.append(b"[")?;
    let start = output.position();
    if let Some(instructions) = instructions {
        output.append(br#"{"role":"system","content":"#)?;
        output.quoted(instructions)?;
        output.append(b"}")?;
    }
    if let Some(messages) = messages.filter(|messages| messages.starts_with('[')) {
        let contents = &messages[1..messages.len() - 1];
        if !contents.is_empty() {
            output.separator(start)?;
            output.append(contents.as_bytes())?;
        }
    } else if let Some(items) = input.filter(|input| input.starts_with('[')) {
        write_input_items(output, items, start)?;
    } else {
        output.separator(start)?;
        output.append(br#"{"role":"user","content":"#)?;
        let content = input
            .filter(|input| string_body(input).is_some())
            .unwrap_or(r#""""#);
        output.append(content.as_bytes())?;
        output.append(b"}")?;
    }
    output.append(b"]")
}

fn write_tools(output: &mut JsonOutput, tools: &str) -> Result<(), KernelError> {
    let mut tools = array_entries(tools, 0)?.filter(|tool| match tool {
        Ok(tool) => last_member(tool, "type") == Some(r#""function""#),
        Err(_) => true,
    });
    let Some(first) = tools.next().transpose()? else {
        return Ok(());
    };
    output.append(br#","tools":["#)?;
    output.append(first.as_bytes())?;
    for tool in tools {
        output.append(b",")?;
        output.append(tool?.as_bytes())?;
    }
    output.append(b"]")
}

fn write_tool_choice(output: &mut JsonOutput, choice: &str) -> Result<(), KernelError> {
    if matches!(choice, r#""auto""# | r#""none""# | r#""required""#) {
        output.append(br#","tool_choice":"#)?;
        return output.append(choice.as_bytes());
    }
    let [kind, name, function] = last_members(choice, ["type", "name", "function"]);
    if kind == Some(r#""function""#) {
        let name = name
            .filter(|name| string_body(name).is_some())
            .or_else(|| function.and_then(|function| last_member(function, "name")));
        if let Some(name) = name.filter(|name| nonblank_string(name)) {
            output.append(br#","tool_choice":{"type":"function","function":{"name":"#)?;
            output.append(name.as_bytes())?;
            output.append(b"}}")?;
        }
    }
    Ok(())
}

pub(super) fn write_request(
    output: &mut JsonOutput,
    root: &str,
    fields: RequestFields<'_>,
) -> Result<(), KernelError> {
    let [
        model,
        stream,
        messages,
        input,
        tools,
        tool_choice,
        temperature,
        top_p,
        max_output,
        max_tokens,
        max_completion,
        logprobs,
        top_logprobs,
        stop,
        snake_case,
        camel_case,
    ] = last_members(
        root,
        [
            "model",
            "stream",
            "messages",
            "input",
            "tools",
            "tool_choice",
            "temperature",
            "top_p",
            "max_output_tokens",
            "max_tokens",
            "max_completion_tokens",
            "logprobs",
            "top_logprobs",
            "stop",
            "stop_sequences",
            "stopSequences",
        ],
    );

    output.append(b"{")?;
    let start = output.position();
    output.append(br#""model":"#)?;
    if let Some(model) = fields.model {
        output.quoted(model_name(model))?;
    } else {
        output.append(
            model
                .filter(|model| string_body(model).is_some())
                .unwrap_or(r#""deepseek-chat""#)
                .as_bytes(),
        )?;
    }
    output.append(br#","stream":"#)?;
    output.append(if stream == Some("true") {
        b"true"
    } else {
        b"false"
    })?;
    output.append(br#","messages":"#)?;
    write_messages(output, messages, input, fields.instructions)?;
    if let Some(tools) = tools.filter(|tools| tools.starts_with('[')) {
        write_tools(output, tools)?;
    }
    if let Some(choice) = tool_choice
        && !matches!(fields.reasoning, Some(ProviderReasoning::Enabled(_)))
    {
        write_tool_choice(output, choice)?;
    }
    append_members(
        output,
        start,
        [
            "temperature",
            "top_p",
            "max_tokens",
            "logprobs",
            "top_logprobs",
            "stop",
        ],
        [
            temperature,
            top_p,
            max_completion.or(max_tokens).or(max_output),
            logprobs,
            top_logprobs,
            stop.or(snake_case).or(camel_case),
        ],
    )?;
    if let Some(user_id) = fields.user_id {
        output.append(br#","user_id":"#)?;
        output.quoted(user_id)?;
    }
    if let Some(reasoning) = fields.reasoning {
        output.append(b",")?;
        reasoning.write_fields(output)?;
    }
    if fields.json_object {
        output.append(br#","response_format":{"type":"json_object"}"#)?;
    }
    output.append(b"}")
}

pub(super) fn write_common_request(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    write_request(
        output,
        exact_object(input.input)?,
        RequestFields {
            model: input.model,
            user_id: input.content,
            instructions: input.reasoning_content,
            json_object: input.sequence_number == 1,
            reasoning: None,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::super::{DeepSeekKernelInput, DeepSeekKernelOperation, deepseek_kernel};

    #[test]
    fn common_request_keeps_model_choices_and_raw_plurality() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::RawCommonRequest);
        input.model = Some(" combo: ; pro | flash ");
        input.sequence_number = 1;
        input.reasoning_content = Some("");
        input.input = Some(
            r#" {"messages":[ ],"input":"skipped","max_tokens":null,
            "max_output_tokens":100,"tool_choice":{"type":"function","name":false,
            "function":{"name":"lookup"}}}"#,
        );
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"model":"pro","stream":false,"messages":[{"role":"system","content":""}, ],"tool_choice":{"type":"function","function":{"name":"lookup"}},"max_tokens":null,"response_format":{"type":"json_object"}}"#,
        );
    }

    #[test]
    fn common_request_keeps_distinct_raw_roles_and_generic_tool_ids() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::RawCommonRequest);
        input.input = Some(
            r#"{"input":[{"role":"developer","content":null,"tool_calls":[
            {"id":null,"function":{"name":"lookup","arguments":false}}]},
            {"role":"tool","id":null,"text":"done"}]}"#,
        );
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"model":"deepseek-chat","stream":false,"messages":[{"role":"developer","content":"","tool_calls":[{"id":null,"type":"function","function":{"name":"lookup","arguments":"false"}}]},{"role":"tool","content":"done","tool_call_id":"call_1"}]}"#,
        );
    }
}
