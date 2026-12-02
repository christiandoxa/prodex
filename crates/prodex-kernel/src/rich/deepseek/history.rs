use crate::{
    KernelError,
    json_scan::{
        consume_literal_codepoint, consume_unicode_unit,
        output::JsonOutput,
        raw::{array_entries, last_member, last_members, string_body},
        root_value_span,
    },
};

use super::{DeepSeekKernelInput, request::chat_role};

pub(super) fn nonblank_string(token: &str) -> bool {
    check_nonblank_string(token).unwrap_or(true)
}

pub(super) fn validated_nonblank_string(token: &str) -> bool {
    check_nonblank_string(token).unwrap_or(false)
}

// A full escape with a nonhex digit is the only outcome treated differently
// by raw identifier matching and string field validation.
fn check_nonblank_string(token: &str) -> Option<bool> {
    let Some(mut bytes) = string_body(token).map(str::as_bytes) else {
        return Some(false);
    };
    while !bytes.is_empty() {
        if let Some(escaped) = bytes.strip_prefix(b"\\") {
            match escaped.split_first() {
                Some((&(b'n' | b'r' | b't' | b'f'), tail)) => bytes = tail,
                Some((&b'u', tail)) if tail.len() >= 4 => {
                    let (unit, tail) = consume_unicode_unit(tail)?;
                    if !char::from_u32(u32::from(unit)).is_some_and(char::is_whitespace) {
                        return Some(true);
                    }
                    bytes = tail;
                }
                Some(_) => return Some(true),
                None => return Some(false),
            }
            continue;
        }
        let Some((point, tail)) = consume_literal_codepoint(bytes) else {
            return Some(false);
        };
        if !char::from_u32(point).is_some_and(char::is_whitespace) {
            return Some(true);
        }
        bytes = tail;
    }
    Some(false)
}

pub(super) struct HistoryItem<'a> {
    kind: Option<&'a str>,
    name: Option<&'a str>,
    call_id: Option<&'a str>,
    tool_call_id: Option<&'a str>,
    id: Option<&'a str>,
}

impl<'a> HistoryItem<'a> {
    pub(super) fn from_raw(item: &'a str) -> Self {
        let [kind, name, call_id, tool_call_id, id] =
            last_members(item, ["type", "name", "call_id", "tool_call_id", "id"]);
        Self {
            kind: kind.and_then(string_body),
            name,
            call_id,
            tool_call_id,
            id,
        }
    }

    pub(super) fn standalone_context(&self) -> bool {
        self.kind == Some("function_call_output")
            && self.name.is_some_and(nonblank_string)
            && [self.call_id, self.tool_call_id]
                .into_iter()
                .flatten()
                .all(|owner| owner.starts_with('n'))
    }

    fn output_call_id(&self) -> Option<&'a str> {
        if !matches!(
            self.kind,
            Some(
                "function_call_output"
                    | "custom_tool_call_output"
                    | "mcp_call_output"
                    | "mcp_tool_result"
            ),
        ) || self.standalone_context()
        {
            return None;
        }
        self.first_id()
    }

    pub(super) fn first_id(&self) -> Option<&'a str> {
        [self.call_id, self.tool_call_id, self.id]
            .into_iter()
            .flatten()
            .find(|value| string_body(value).is_some())
    }
}

fn complete_value(value: &str) -> Result<&str, KernelError> {
    let span = root_value_span(value.as_bytes()).ok_or(KernelError::InvalidInput)?;
    Ok(&value[span])
}

pub(super) fn write_history_call_id(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    let source = complete_value(input.input.ok_or(KernelError::InvalidInput)?)?;
    if source.starts_with('[') {
        for item in array_entries(source, 0)? {
            if let Some(id) = HistoryItem::from_raw(item?).output_call_id() {
                return output.append(if nonblank_string(id) {
                    id.as_bytes()
                } else {
                    b"null"
                });
            }
        }
    }
    output.append(b"null")
}

pub(super) fn write_history_contains_call_id(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    let history = complete_value(input.messages.ok_or(KernelError::InvalidInput)?)?;
    let call_id = input.call_id.ok_or(KernelError::InvalidInput)?;
    let token = complete_value(call_id)?;
    if !history.starts_with('[') || string_body(token).is_none() {
        return output.append(b"false");
    }
    for message in array_entries(history, 0)? {
        if let Some(calls) =
            last_member(message?, "tool_calls").filter(|calls| calls.starts_with('['))
        {
            for call in array_entries(calls, 0)? {
                if last_member(call?, "id") == Some(call_id) {
                    return output.append(b"true");
                }
            }
        }
    }
    output.append(b"false")
}

pub(super) fn write_standalone_context(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    let source = input.item.ok_or(KernelError::InvalidInput)?;
    let span = root_value_span(source.as_bytes()).ok_or(KernelError::InvalidInput)?;
    let is_context =
        span.end == source.len() && HistoryItem::from_raw(&source[span]).standalone_context();
    output.append(if is_context { b"true" } else { b"false" })
}

fn write_string_array(output: &mut JsonOutput, tokens: &[&str]) -> Result<(), KernelError> {
    output.append(b"[")?;
    let start = output.position();
    for token in tokens {
        output.separator(start)?;
        output.append(token.as_bytes())?;
    }
    output.append(b"]")
}

pub(super) fn write_history_summary(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    let source = input.messages.ok_or(KernelError::InvalidInput)?;
    let span = root_value_span(source.as_bytes()).ok_or(KernelError::InvalidInput)?;
    if span.end != source.len() {
        return Err(KernelError::InvalidInput);
    }

    let mut tool_call_ids = Vec::new();
    let mut tool_output_call_ids = Vec::new();
    let mut signatures = Vec::new();
    let mut system_messages = Vec::new();
    for message in array_entries(&source[span], 0)? {
        let [calls, role, output_id, content] =
            last_members(message?, ["tool_calls", "role", "tool_call_id", "content"]);
        if let Some(calls) = calls.filter(|calls| calls.starts_with('[')) {
            for call in array_entries(calls, 0)? {
                if let Some(id) = last_member(call?, "id").filter(|id| nonblank_string(id)) {
                    tool_call_ids.push(id);
                }
            }
        }

        let Some(role) = role.and_then(string_body) else {
            continue;
        };
        if role == "tool"
            && let Some(id) = output_id.filter(|id| nonblank_string(id))
        {
            tool_output_call_ids.push(id);
        }
        if let Some(content) = content.filter(|content| nonblank_string(content)) {
            signatures.push((chat_role(role), content));
            if role == "system" {
                system_messages.push(content);
            }
        }
    }

    output.append(br#"{"tool_call_ids":"#)?;
    write_string_array(output, &tool_call_ids)?;
    output.append(br#","tool_output_call_ids":"#)?;
    write_string_array(output, &tool_output_call_ids)?;
    output.append(br#","signatures":["#)?;
    let start = output.position();
    for (role, content) in signatures {
        output.separator(start)?;
        output.append(br#"{"role":"#)?;
        output.quoted(role)?;
        output.append(br#","content":"#)?;
        output.append(content.as_bytes())?;
        output.append(b"}")?;
    }
    output.append(br#"],"system_messages":"#)?;
    write_string_array(output, &system_messages)?;
    output.append(b"}")
}

#[cfg(test)]
mod tests {
    use super::super::{DeepSeekKernelOperation, deepseek_kernel};
    use super::*;

    #[test]
    fn history_match_keeps_serialized_identifier_bytes() {
        let mut input =
            DeepSeekKernelInput::new(DeepSeekKernelOperation::ResponsesHistoryContainsCallId);
        input.messages = Some(r#"[{"tool_calls":[{"id":"\u0061"}]}]"#);
        input.call_id = Some(r#""a""#);
        assert_eq!(deepseek_kernel(input).unwrap(), b"false");
        input.call_id = Some(r#""\u0061""#);
        assert_eq!(deepseek_kernel(input).unwrap(), b"true");
        input.call_id = Some(r#" "\u0061" "#);
        assert_eq!(deepseek_kernel(input).unwrap(), b"false");
    }

    #[test]
    fn history_key_skips_context_and_stops_at_first_blank_identifier() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::ResponsesHistoryCallId);
        input.input = Some(
            r#" [
            {"type":"function_call_output","name":"context","id":"record"},
            {"type":"function_call_output","call_id":null,"tool_call_id":"chosen"}
        ] "#,
        );
        assert_eq!(deepseek_kernel(input).unwrap(), br#""chosen""#);
        input.input = Some(
            r#"[{"type":"function_call_output","call_id":"\u3000","id":"unused"},
            {"type":"function_call_output","call_id":"later"}]"#,
        );
        assert_eq!(deepseek_kernel(input).unwrap(), b"null");
    }

    #[test]
    fn history_summary_preserves_order_duplicate_ids_and_exact_system_roles() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::ResponsesHistorySummary);
        input.messages = Some(
            r#" [
            {"role":"assistant","tool_calls":[{"id":"first"},{"id":"\u3000"},{"id":"first"}]},
            {"role":"developer","content":"dev"},
            {"role":"tool","tool_call_id":"output","content":"done"},
            {"role":"system","content":"\u0041"},
            {"role":"sy\u0073tem","content":"unknown role"}
        ]"#,
        );
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"tool_call_ids":["first","first"],"tool_output_call_ids":["output"],"signatures":[{"role":"system","content":"dev"},{"role":"tool","content":"done"},{"role":"system","content":"\u0041"},{"role":"user","content":"unknown role"}],"system_messages":["\u0041"]}"#,
        );

        input.messages = Some("[] ");
        assert_eq!(deepseek_kernel(input), Err(KernelError::InvalidInput));
    }

    #[test]
    fn history_summary_keeps_distinct_aggregate_and_per_view_limits() {
        let padding = "x".repeat(super::super::DEEPSEEK_KERNEL_MAX_BYTES + 1);
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::ResponsesHistorySummary);
        input.messages = Some("[]");
        input.call_id = Some(&padding);
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"tool_call_ids":[],"tool_output_call_ids":[],"signatures":[],"system_messages":[]}"#,
        );

        input.call_id = None;
        input.messages = Some(&padding);
        assert_eq!(
            deepseek_kernel(input),
            Err(KernelError::Structured(crate::KernelIssue {
                domain: 8,
                kind: 1,
                field: 0,
                object_index: -1,
                byte_offset: 0,
                byte_length: 1,
                expected: 0,
            })),
        );
    }
}
