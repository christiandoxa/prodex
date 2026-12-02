use crate::{
    KernelError,
    json_scan::{
        output::JsonOutput,
        raw::{array_entries, last_member, last_members, string_body},
        root_value_span,
    },
};

use super::{
    DeepSeekKernelInput,
    content::text_part,
    history::{HistoryItem, nonblank_string, validated_nonblank_string},
};

type ItemIssue<'a> = (u64, Option<&'a str>);
const ACCEPTED: ItemIssue<'static> = (0, None);

fn content_part_issue(part: &str, gemini: bool) -> Option<ItemIssue<'_>> {
    if !part.starts_with('{') {
        return None;
    }
    let [cache_control, kind] = last_members(part, ["cache_control", "type"]);
    if cache_control.is_some() {
        return Some((6, None));
    }
    if text_part(part).is_some() {
        return None;
    }
    let Some(kind) = kind else {
        return Some((7, None));
    };
    match string_body(kind) {
        Some(
            "input_image" | "image_url" | "input_file" | "file" | "media" | "input_audio"
            | "input_video",
        ) if gemini => None,
        Some("input_text") => Some((19, None)),
        Some("output_text") => Some((20, None)),
        Some("text") => Some((21, None)),
        _ => Some((8, Some(kind))),
    }
}

fn message_issue(item: &str, gemini: bool) -> ItemIssue<'_> {
    let [role, content] = last_members(item, ["role", "content"]);
    if let Some(role) = role {
        match string_body(role) {
            None => return (3, None),
            Some("user" | "assistant" | "system" | "developer") => {}
            Some(_) => return (4, Some(role)),
        }
    }
    let Some(content) = content else {
        return ACCEPTED;
    };
    if content.starts_with('"') {
        return ACCEPTED;
    }
    if content.starts_with('{') {
        return content_part_issue(content, gemini).unwrap_or(ACCEPTED);
    }
    let Ok(mut parts) = array_entries(content, 0) else {
        return (5, None);
    };
    parts
        .find_map(|part| match part {
            Ok(part) => content_part_issue(part, gemini),
            Err(_) => Some((5, None)),
        })
        .unwrap_or(ACCEPTED)
}

fn plain_reasoning_parts(parts: &str) -> bool {
    let Ok(mut parts) = array_entries(parts, 0) else {
        return false;
    };
    parts.all(|part| {
        part.is_ok_and(|part| {
            let [kind, text] = last_members(part, ["type", "text"]);
            text.and_then(string_body).is_some()
                && matches!(
                    kind.and_then(string_body),
                    Some("summary_text" | "reasoning_text")
                )
        })
    })
}

fn plain_reasoning(item: &str) -> bool {
    let [encrypted, summary, content] =
        last_members(item, ["encrypted_content", "summary", "content"]);
    if encrypted.is_some_and(|value| !value.starts_with('n')) {
        return false;
    }
    [summary, content]
        .into_iter()
        .flatten()
        .all(|part| part.starts_with('n') || plain_reasoning_parts(part))
}

fn shell_issue(item: &str) -> ItemIssue<'static> {
    let [action, command] = last_members(item, ["action", "command"]);
    let command = if let Some(action) = action.filter(|action| action.starts_with('{')) {
        if let Some(arguments) = last_member(action, "command") {
            let Ok(mut arguments) = array_entries(arguments, 0) else {
                return (13, None);
            };
            if arguments
                .next()
                .is_some_and(|argument| argument.is_ok_and(validated_nonblank_string))
                && arguments.all(|argument| argument.is_ok_and(validated_nonblank_string))
            {
                return ACCEPTED;
            }
            return (13, None);
        }
        None
    } else {
        command
    };
    if command.is_some_and(nonblank_string) {
        ACCEPTED
    } else {
        (14, None)
    }
}

fn tool_name(item: &str) -> Option<&str> {
    let [name, alias, legacy, function] =
        last_members(item, ["name", "tool_name", "__missing__", "function"]);
    [name, alias, legacy]
        .into_iter()
        .flatten()
        .find(|value| string_body(value).is_some())
        .or_else(|| function.and_then(|value| last_member(value, "name")))
}

fn item_issue(item: &str, gemini: bool) -> ItemIssue<'_> {
    let [prefix, kind] = last_members(item, ["prefix", "type"]);
    if prefix.is_some() {
        return (2, None);
    }
    let Some(kind) = kind else {
        return ACCEPTED;
    };
    let kind_name = string_body(kind);
    match kind_name {
        Some("reasoning") => return (if plain_reasoning(item) { 0 } else { 15 }, Some(kind)),
        Some("message") => return message_issue(item, gemini),
        _ => {}
    }
    let call = matches!(
        kind_name,
        Some("function_call" | "custom_tool_call" | "mcp_call")
    );
    let output = matches!(
        kind_name,
        Some(
            "function_call_output"
                | "custom_tool_call_output"
                | "mcp_tool_result"
                | "mcp_call_output",
        )
    );
    let shell = kind_name == Some("local_shell_call");
    if call || output || shell {
        let history = HistoryItem::from_raw(item);
        if (!output || !history.standalone_context())
            && !history.first_id().is_some_and(nonblank_string)
        {
            return (10, None);
        }
    }
    if call {
        return if tool_name(item).is_some_and(nonblank_string) {
            ACCEPTED
        } else {
            (11, None)
        };
    }
    if output {
        let has_result = last_members(item, ["output", "content", "result", "error"])
            .into_iter()
            .any(|value| value.is_some());
        return if has_result { ACCEPTED } else { (12, None) };
    }
    if shell {
        return shell_issue(item);
    }
    (15, Some(kind))
}

pub(super) fn write_input_item_validation(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    let item = input.item.ok_or(KernelError::InvalidInput)?;
    let span = root_value_span(item.as_bytes()).ok_or(KernelError::InvalidInput)?;
    let (tag, detail) = if span.end == item.len() && item[span.start..].starts_with('{') {
        item_issue(&item[span], input.stream)
    } else {
        (1, None)
    };
    output.append(br#"{"tag":"#)?;
    output.unsigned(tag)?;
    if let Some(detail) = detail {
        output.append(br#","detail":"#)?;
        output.append(detail.as_bytes())?;
    }
    output.append(b"}")
}

#[cfg(test)]
mod tests {
    use super::super::{DeepSeekKernelOperation, deepseek_kernel};
    use super::*;

    #[test]
    fn input_validation_keeps_precedence_and_raw_detail() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::InputItemValidation);
        for (item, expected) in [
            (
                r#" {"prefix":null,"type":"message","role":false}"#,
                br#"{"tag":2}"#.as_slice(),
            ),
            (
                r#" {"type":"message","role":"\u0075ser","content":null}"#,
                br#"{"tag":4,"detail":"\u0075ser"}"#,
            ),
            (
                r#"{"type":"reasoning","summary":[{"type":"summary_text","text":""}]}"#,
                br#"{"tag":0,"detail":"reasoning"}"#,
            ),
            (
                r#"{"type":"reasoning","encrypted_content":false}"#,
                br#"{"tag":15,"detail":"reasoning"}"#,
            ),
            (
                r#"{"type":"function_call","call_id":"","tool_call_id":"later"}"#,
                br#"{"tag":10}"#,
            ),
            (
                r#"{"type":"function_call_output","name":"context","output":null}"#,
                br#"{"tag":0}"#,
            ),
            (
                r#"{"type":"message","content":{"type":"input_text"}}"#,
                br#"{"tag":19}"#,
            ),
            (r#"{} "#, br#"{"tag":1}"#),
        ] {
            input.item = Some(item);
            assert_eq!(deepseek_kernel(input).unwrap(), expected, "{item}");
        }
    }

    #[test]
    fn input_validation_keeps_shell_argument_hex_and_provider_media_rules() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::InputItemValidation);
        input.item = Some(
            r#"{"type":"local_shell_call","call_id":"\uG000",
            "action":{"command":["\uG000"]}}"#,
        );
        assert_eq!(deepseek_kernel(input).unwrap(), br#"{"tag":13}"#);
        input.item = Some(
            r#"{"type":"local_shell_call","call_id":"\uG000",
            "action":{"command":["\u3"]}}"#,
        );
        assert_eq!(deepseek_kernel(input).unwrap(), br#"{"tag":0}"#);

        input.item = Some(r#"{"type":"message","content":{"type":"input_audio"}}"#);
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"tag":8,"detail":"input_audio"}"#
        );
        input.stream = true;
        assert_eq!(deepseek_kernel(input).unwrap(), br#"{"tag":0}"#);
    }
}
