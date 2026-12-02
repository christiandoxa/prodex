use crate::json_scan::raw::{array_entries, last_member, last_members, string_body};

use super::super::history::validated_nonblank_string;

fn is_string(value: &str) -> bool {
    string_body(value).is_some()
}

fn all_items(raw: &str, mut accepted: impl FnMut(&str) -> bool) -> bool {
    array_entries(raw, 0)
        .is_ok_and(|mut entries| entries.all(|entry| entry.is_ok_and(&mut accepted)))
}

fn content_item(item: &str) -> bool {
    if !item.starts_with('{') {
        return false;
    }
    let [kind, text, input, output] =
        last_members(item, ["type", "text", "input_text", "output_text"]);
    kind.is_none_or(|kind| {
        matches!(
            string_body(kind),
            Some("input_text" | "output_text" | "text")
        )
    }) && text.or(input).or(output).is_some_and(is_string)
}

fn input_item(item: &str) -> bool {
    if !item.starts_with('{') {
        return false;
    }
    let [
        kind,
        role,
        content,
        call_id,
        tool_call_id,
        id,
        name,
        tool_name,
        function,
        output,
        result,
        error,
        command,
        action,
    ] = last_members(
        item,
        [
            "type",
            "role",
            "content",
            "call_id",
            "tool_call_id",
            "id",
            "name",
            "tool_name",
            "function",
            "output",
            "result",
            "error",
            "command",
            "action",
        ],
    );
    let first_id = call_id.or(tool_call_id).or(id);
    let id_shape = first_id.is_none_or(is_string);
    let has_result = output.or(content).or(result).or(error).is_some();
    let direct_name = name.or(tool_name);
    match kind {
        Some(r#""function_call_output""#) => call_id.is_some_and(is_string) && output.is_some(),
        Some(r#""mcp_tool_result""# | r#""mcp_call_output""#) => {
            first_id.is_some_and(is_string) && has_result
        }
        Some(r#""custom_tool_call_output""#) => call_id.is_some_and(is_string) && has_result,
        Some(r#""function_call""# | r#""mcp_call""#) => {
            direct_name
                .or_else(|| function.and_then(|function| last_member(function, "name")))
                .is_some_and(is_string)
                && id_shape
        }
        Some(r#""custom_tool_call""#) => direct_name.is_some_and(is_string) && id_shape,
        Some(r#""local_shell_call""#) => {
            let has_command = command.is_some_and(is_string)
                || action
                    .and_then(|action| last_member(action, "command"))
                    .is_some_and(|command| all_items(command, is_string));
            has_command && id_shape
        }
        None | Some(r#""message""#) => {
            role.is_none_or(|role| {
                matches!(
                    string_body(role),
                    Some("system" | "user" | "assistant" | "tool")
                )
            }) && content
                .is_none_or(|content| is_string(content) || all_items(content, content_item))
        }
        _ => false,
    }
}

fn function_tool(tool: &str) -> bool {
    let [kind, function] = last_members(tool, ["type", "function"]);
    kind.and_then(string_body) == Some("function")
        && function
            .and_then(|function| last_member(function, "name"))
            .is_some_and(validated_nonblank_string)
}

fn tool_choice(choice: &str) -> bool {
    if choice == "null" {
        return true;
    }
    if let Some(choice) = string_body(choice) {
        return matches!(choice, "auto" | "none" | "required");
    }
    let [kind, name] = last_members(choice, ["type", "name"]);
    kind.and_then(string_body) == Some("function") && name.is_some_and(validated_nonblank_string)
}

pub(super) fn eligible(root: &str, previous_response_bound: bool) -> bool {
    let [search, safety, format, tools, choice, input] = last_members(
        root,
        [
            "web_search_options",
            "safety_identifier",
            "response_format",
            "tools",
            "tool_choice",
            "input",
        ],
    );
    if previous_response_bound || search.is_some() || safety.is_some() {
        return false;
    }
    if let Some(format) = format
        && !matches!(
            last_member(format, "type").and_then(string_body),
            Some("text" | "json_object" | "json_schema" | "json" | "structured_output")
        )
    {
        return false;
    }
    tools.is_none_or(|tools| all_items(tools, function_tool))
        && choice.is_none_or(tool_choice)
        && input.is_some_and(|input| is_string(input) || all_items(input, input_item))
}

#[cfg(test)]
mod tests {
    use super::super::{DeepSeekRequestPolicyOperation::SimpleRequest, deepseek_request_policy};

    #[test]
    fn simple_request_keeps_bound_route_and_first_present_aliases() {
        for (raw, tag) in [
            (
                r#"{"input":[{"type":"mcp_call_output","tool_call_id":"id","result":null}]}"#,
                0,
            ),
            (
                r#"{"input":[{"type":"mcp_call_output","call_id":null,"tool_call_id":"id","result":null}]}"#,
                1,
            ),
            (
                r#"{"input":[{"content":[{"text":null,"input_text":"later"}]}]}"#,
                1,
            ),
            (r#"{"input":[{"content":[{"input_text":"first"}]}]}"#, 0),
            (r#"{"input":[{"role":"developer","content":"later"}]}"#, 1),
            (
                r#"{"input":"first","tools":[{"type":"function","name":"direct"}]}"#,
                1,
            ),
        ] {
            assert_eq!(
                deepseek_request_policy(SimpleRequest, raw, false, 0)
                    .unwrap()
                    .tag,
                tag
            );
            assert_eq!(
                deepseek_request_policy(SimpleRequest, raw, true, 0)
                    .unwrap()
                    .tag,
                1
            );
        }
    }

    #[test]
    fn simple_request_accepts_empty_shell_arrays_and_literal_null_choice() {
        let raw =
            r#"{"tool_choice":null,"input":[{"type":"local_shell_call","action":{"command":[]}}]}"#;
        assert_eq!(
            deepseek_request_policy(SimpleRequest, raw, false, 0)
                .unwrap()
                .tag,
            0
        );
        let raw = r#"{"response_format":null,"tool_choice":null,"input":[]}"#;
        assert_eq!(
            deepseek_request_policy(SimpleRequest, raw, false, 0)
                .unwrap()
                .tag,
            1
        );
    }
}
