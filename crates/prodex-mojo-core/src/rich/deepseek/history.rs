use crate::{
    MojoError,
    json_scan::{
        consume_literal_codepoint, consume_unicode_unit,
        output::JsonOutput,
        raw::{array_entries, last_member, last_members, string_body},
        root_value_span,
    },
};

use super::DeepSeekKernelInput;

fn nonblank_string(token: &str) -> bool {
    let Some(mut bytes) = string_body(token).map(str::as_bytes) else {
        return false;
    };
    while !bytes.is_empty() {
        if let Some(escaped) = bytes.strip_prefix(b"\\") {
            match escaped.split_first() {
                Some((&(b'n' | b'r' | b't' | b'f'), tail)) => bytes = tail,
                Some((&b'u', tail)) => {
                    let Some((unit, tail)) = consume_unicode_unit(tail) else {
                        return true;
                    };
                    if !char::from_u32(u32::from(unit)).is_some_and(char::is_whitespace) {
                        return true;
                    }
                    bytes = tail;
                }
                Some(_) => return true,
                None => return false,
            }
            continue;
        }
        let Some((point, tail)) = consume_literal_codepoint(bytes) else {
            return false;
        };
        if !char::from_u32(point).is_some_and(char::is_whitespace) {
            return true;
        }
        bytes = tail;
    }
    false
}

struct HistoryItem<'a> {
    kind: Option<&'a str>,
    name: Option<&'a str>,
    call_id: Option<&'a str>,
    tool_call_id: Option<&'a str>,
    id: Option<&'a str>,
}

impl<'a> HistoryItem<'a> {
    fn from_raw(item: &'a str) -> Self {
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

    fn standalone_context(&self) -> bool {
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
        [self.call_id, self.tool_call_id, self.id]
            .into_iter()
            .flatten()
            .find(|value| string_body(value).is_some())
    }
}

fn complete_value(value: &str) -> Result<&str, MojoError> {
    let span = root_value_span(value.as_bytes()).ok_or(MojoError::InvalidInput)?;
    Ok(&value[span])
}

pub(super) fn write_history_call_id(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let source = complete_value(input.input.ok_or(MojoError::InvalidInput)?)?;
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
) -> Result<(), MojoError> {
    let history = complete_value(input.messages.ok_or(MojoError::InvalidInput)?)?;
    let call_id = input.call_id.ok_or(MojoError::InvalidInput)?;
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
) -> Result<(), MojoError> {
    let source = input.item.ok_or(MojoError::InvalidInput)?;
    let span = root_value_span(source.as_bytes()).ok_or(MojoError::InvalidInput)?;
    let is_context =
        span.end == source.len() && HistoryItem::from_raw(&source[span]).standalone_context();
    output.append(if is_context { b"true" } else { b"false" })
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
}
