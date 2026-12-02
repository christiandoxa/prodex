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
    raw_projection::{exact_object, write_object},
};

pub(super) fn text_part(part: &str) -> Option<&str> {
    string_body(part).or_else(|| {
        last_members(part, ["text", "input_text", "output_text"])
            .into_iter()
            .flatten()
            .find_map(string_body)
    })
}

fn write_text_array(output: &mut JsonOutput, content: &str) -> Result<(), KernelError> {
    output.append(b"\"")?;
    let mut first = true;
    for part in array_entries(content, 0)? {
        if let Some(text) = text_part(part?) {
            if !first {
                output.append(br"\n")?;
            }
            first = false;
            output.append(text.as_bytes())?;
        }
    }
    output.append(b"\"")
}

pub(super) fn write_responses_content_text(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    let source = input.input.ok_or(KernelError::InvalidInput)?;
    let span = root_value_span(source.as_bytes())
        .filter(|span| span.end == source.len())
        .ok_or(KernelError::InvalidInput)?;
    write_content_text(output, &source[span])
}

pub(super) fn write_content_text(output: &mut JsonOutput, token: &str) -> Result<(), KernelError> {
    if token.starts_with('[') {
        write_text_array(output, token)
    } else if token.starts_with('"') {
        output.append(token.as_bytes())
    } else {
        output.quoted(token)
    }
}

pub(super) fn write_text_or_empty(
    output: &mut JsonOutput,
    token: Option<&str>,
) -> Result<(), KernelError> {
    let token = token
        .filter(|token| token.starts_with('[') || token.starts_with('"'))
        .unwrap_or(r#""""#);
    write_content_text(output, token)
}

pub(super) fn write_chat_assistant_messages(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    let root = exact_object(input.response)?;
    let Some(choices) = last_member(root, "choices").filter(|choices| choices.starts_with('['))
    else {
        return output.append(b"[]");
    };
    let Some(choice) = array_entries(choices, 0)?.next().transpose()? else {
        return output.append(b"[]");
    };
    if !choice.starts_with('{') {
        return Err(KernelError::InvalidInput);
    }
    let Some(message) = last_member(choice, "message").filter(|message| message.starts_with('{'))
    else {
        return output.append(b"[]");
    };
    let [content, reasoning, calls] =
        last_members(message, ["content", "reasoning_content", "tool_calls"]);
    let content = content.filter(|value| string_body(value).is_some());
    let reasoning =
        reasoning.filter(|value| string_body(value).is_some_and(|body| !body.is_empty()));
    if !content
        .and_then(string_body)
        .is_some_and(|body| !body.is_empty())
        && reasoning.is_none()
        && calls.is_none()
    {
        return output.append(b"[]");
    }

    let default_content = if calls.is_some() { r#""""# } else { "null" };
    output.append(b"[")?;
    write_object(
        output,
        ["role", "content", "reasoning_content", "tool_calls"],
        [
            Some(r#""assistant""#),
            Some(content.unwrap_or(default_content)),
            reasoning,
            calls,
        ],
    )?;
    output.append(b"]")
}

#[cfg(test)]
mod tests {
    use super::super::{DeepSeekKernelOperation, deepseek_kernel};
    use super::*;

    #[test]
    fn responses_content_joins_raw_string_parts_and_keeps_empty_aliases() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::ResponsesContentText);
        input.input = Some(
            r#" ["", {"text":false,"input_text":"\u0061","output_text":"unused"},
            {"text":"","input_text":"unused"},null,{"output_text":"\/雪"}]"#,
        );
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            r#""\n\u0061\n\n\/雪""#.as_bytes()
        );

        input.input = Some("{\"scalar\":\t[null]}");
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#""{\"scalar\":\t[null]}""#
        );
        input.input = Some("[\"a\"] ");
        assert_eq!(deepseek_kernel(input), Err(KernelError::InvalidInput));
    }

    #[test]
    fn assistant_projection_keeps_first_choice_and_distinguishes_null_calls() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::ChatAssistantMessages);
        input.response = Some(
            r#"{"choices":[{"message":{"tool_calls":null,
            "reasoning_content":"\u0061","content":false}},
            {"message":{"content":"ignored"}}]}"#,
        );
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"[{"role":"assistant","content":"","reasoning_content":"\u0061","tool_calls":null}]"#,
        );

        input.response =
            Some(r#" {"choices":[{"message":{"reasoning_content":" ","content":false}}]}"#);
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"[{"role":"assistant","content":null,"reasoning_content":" "}]"#,
        );

        input.response =
            Some(r#"{"choices":[{"message":{"content":""}}, {"message":{"content":"ignored"}}]}"#);
        assert_eq!(deepseek_kernel(input).unwrap(), b"[]");
        input.response = Some(r#"{"choices":[null, {"message":{"content":"ignored"}}]}"#);
        assert_eq!(deepseek_kernel(input), Err(KernelError::InvalidInput));
    }
}
