use crate::{
    MojoError,
    json_scan::{output::JsonOutput, raw::last_members},
};

use super::{
    DeepSeekKernelInput, DeepSeekKernelOperation,
    raw_projection::{exact_object, write_object},
};

pub(super) fn write_prompt_message(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let role = match input.operation {
        DeepSeekKernelOperation::SystemMessage => "system",
        DeepSeekKernelOperation::UserMessage => "user",
        _ => return Err(MojoError::InvalidInput),
    };
    output.append(br#"{"role":"#)?;
    output.quoted(role)?;
    output.append(br#","content":"#)?;
    output.quoted(input.content.unwrap_or_default())?;
    output.append(b"}")
}

pub(super) fn write_primitive_fields(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let source = exact_object(input.input)?;
    let [
        temperature,
        top_p,
        max_output,
        max_tokens,
        max_completion,
        logprobs,
    ] = last_members(
        source,
        [
            "temperature",
            "top_p",
            "max_output_tokens",
            "max_tokens",
            "max_completion_tokens",
            "logprobs",
        ],
    );
    write_object(
        output,
        ["temperature", "top_p", "max_tokens", "logprobs"],
        [
            temperature,
            top_p,
            max_completion.or(max_tokens).or(max_output),
            logprobs,
        ],
    )
}

pub(super) fn write_reasoning_parameters(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let requested = input
        .reasoning_content
        .ok_or(MojoError::InvalidInput)?
        .trim();
    let (compatibility, effort) = [
        ("xhigh", "high", Some("max")),
        ("max", "high", Some("max")),
        ("high", "high", Some("high")),
        ("medium", "medium", Some("high")),
        ("low", "low", Some("low")),
        ("minimal", "minimal", None),
        ("none", "none", None),
    ]
    .into_iter()
    .find_map(|(name, compatibility, effort)| {
        name.eq_ignore_ascii_case(requested)
            .then_some((compatibility, effort))
    })
    .ok_or(MojoError::InvalidInput)?;

    if input.stream {
        output.append(br#"{"reasoning_effort":"#)?;
        output.quoted(compatibility)?;
    } else if let Some(effort) = effort {
        output.append(br#"{"thinking":{"type":"enabled"},"reasoning_effort":"#)?;
        output.quoted(effort)?;
    } else {
        return output.append(br#"{"thinking":{"type":"disabled"}}"#);
    }
    output.append(b"}")
}

pub(super) fn write_response_format(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    input
        .role
        .filter(|role| !role.is_empty())
        .ok_or(MojoError::InvalidInput)?;
    output.append(br#"{"type":"json_object"}"#)
}

pub(super) fn write_user_id(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let id = input.input.ok_or(MojoError::InvalidInput)?.trim();
    if id.len() <= 512
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        output.quoted(id)
    } else {
        output.append(b"null")
    }
}

#[cfg(test)]
mod tests {
    use super::super::deepseek_kernel;
    use super::*;

    #[test]
    fn fixed_role_messages_keep_absent_and_literal_null_content() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::SystemMessage);
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"role":"system","content":""}"#
        );

        input.operation = DeepSeekKernelOperation::UserMessage;
        input.content = Some("null");
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"role":"user","content":"null"}"#
        );

        input.content = Some("雪\n\"text\"\u{0000}");
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            "{\"role\":\"user\",\"content\":\"雪\\n\\\"text\\\"\\u0000\"}".as_bytes(),
        );
    }

    #[test]
    fn request_projection_keeps_max_alias_presence_and_role_format() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::PrimitiveRequestFields);
        input.input = Some(
            r#" {"max_completion_tokens":null,"max_output_tokens":20,"max_tokens":12,"temperature":1.00,"logprobs":false}"#,
        );
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"temperature":1.00,"max_tokens":null,"logprobs":false}"#,
        );
        input.input = Some("{} ");
        assert_eq!(deepseek_kernel(input), Err(MojoError::InvalidInput));

        input.operation = DeepSeekKernelOperation::ResponseFormat;
        assert_eq!(deepseek_kernel(input), Err(MojoError::InvalidInput));
        input.role = Some(" ");
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"type":"json_object"}"#
        );
    }

    #[test]
    fn reasoning_parameters_and_user_id_keep_dialect_and_byte_limits() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::ReasoningParameters);
        input.reasoning_content = Some("\u{3000} XhiGH \u{0085}");
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"thinking":{"type":"enabled"},"reasoning_effort":"max"}"#,
        );
        input.stream = true;
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"reasoning_effort":"high"}"#
        );

        let accepted = format!("\u{3000}{}_\u{2000}", "x".repeat(511));
        input.operation = DeepSeekKernelOperation::UserId;
        input.input = Some("\u{3000}\t");
        assert_eq!(deepseek_kernel(input).unwrap(), br#""""#);
        input.input = Some(&accepted);
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            format!("\"{}\"", accepted.trim()).as_bytes()
        );
        let too_long = format!("{}z", accepted.trim());
        input.input = Some(&too_long);
        assert_eq!(deepseek_kernel(input).unwrap(), b"null");
    }
}
