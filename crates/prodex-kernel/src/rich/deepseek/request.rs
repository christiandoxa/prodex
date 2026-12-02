use crate::{
    KernelError,
    json_scan::{
        output::JsonOutput,
        raw::{last_members, trim_start},
    },
};

use super::{
    DeepSeekKernelInput, DeepSeekKernelOperation,
    raw_projection::{exact_object, write_object},
};

pub(super) fn write_prompt_message(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    let role = match input.operation {
        DeepSeekKernelOperation::SystemMessage => "system",
        DeepSeekKernelOperation::UserMessage => "user",
        _ => return Err(KernelError::InvalidInput),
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
) -> Result<(), KernelError> {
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

#[derive(Clone, Copy)]
pub(super) enum ProviderReasoning {
    Enabled(&'static str),
    Disabled,
}

impl ProviderReasoning {
    pub(super) fn write_fields(self, output: &mut JsonOutput) -> Result<(), KernelError> {
        match self {
            Self::Enabled(effort) => {
                output.append(br#""thinking":{"type":"enabled"},"reasoning_effort":"#)?;
                output.quoted(effort)
            }
            Self::Disabled => output.append(br#""thinking":{"type":"disabled"}"#),
        }
    }
}

pub(super) struct ReasoningParameters {
    compatibility: &'static str,
    pub(super) provider: ProviderReasoning,
}

pub(super) fn reasoning_parameters(requested: &str) -> Option<ReasoningParameters> {
    use ProviderReasoning::{Disabled, Enabled};

    let requested = requested.trim();
    [
        ("xhigh", "high", Enabled("max")),
        ("max", "high", Enabled("max")),
        ("high", "high", Enabled("high")),
        ("medium", "medium", Enabled("high")),
        ("low", "low", Enabled("low")),
        ("minimal", "minimal", Disabled),
        ("none", "none", Disabled),
    ]
    .into_iter()
    .find_map(|(name, compatibility, provider)| {
        name.eq_ignore_ascii_case(requested)
            .then_some(ReasoningParameters {
                compatibility,
                provider,
            })
    })
}

pub(super) fn write_reasoning_parameters(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    let parameters = input
        .reasoning_content
        .and_then(reasoning_parameters)
        .ok_or(KernelError::InvalidInput)?;
    output.append(b"{")?;
    if input.stream {
        output.append(br#""reasoning_effort":"#)?;
        output.quoted(parameters.compatibility)?;
    } else {
        parameters.provider.write_fields(output)?;
    }
    output.append(b"}")
}

pub(super) fn write_response_format(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    input
        .role
        .filter(|role| !role.is_empty())
        .ok_or(KernelError::InvalidInput)?;
    output.append(br#"{"type":"json_object"}"#)
}

pub(super) fn validated_user_id(value: &str) -> Option<&str> {
    let id = value.trim();
    (id.len() <= 512
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')))
    .then_some(id)
}

pub(super) fn write_user_id(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    let id = input.input.ok_or(KernelError::InvalidInput)?;
    if let Some(id) = validated_user_id(id) {
        output.quoted(id)
    } else {
        output.append(b"null")
    }
}

fn metadata_interior(fragment: Option<&str>) -> Option<&str> {
    let object = exact_object(fragment).ok()?;
    let contents = trim_start(&object[1..object.len() - 1]);
    (!contents.is_empty()).then_some(contents)
}

pub(super) fn write_request_metadata(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    output.append(b"{")?;
    let start = output.position();
    if let Some(base) = metadata_interior(input.extra) {
        output.append(base.as_bytes())?;
    }
    if let Some(client) = input.item {
        output.separator(start)?;
        output.append(br#""client_metadata":"#)?;
        output.append(client.as_bytes())?;
    }
    if let Some(cache_key) = input.content.filter(|key| !key.is_empty()) {
        output.separator(start)?;
        output.append(br#""prompt_cache_key":"#)?;
        output.quoted(cache_key)?;
    }
    if let Some(retention) = input.reasoning_content {
        output.separator(start)?;
        output.append(br#""prompt_cache_retention":"#)?;
        output.quoted(retention)?;
    }

    let degraded = input.response.zip(input.error_message);
    let omitted = input
        .tool_choice
        .zip(input.arguments)
        .filter(|_| input.stream);
    if input.metadata.is_some() || degraded.is_some() || omitted.is_some() {
        let name = input.name.ok_or(KernelError::InvalidInput)?;
        output.separator(start)?;
        output.quoted(name)?;
        output.append(b":{")?;
        let start = output.position();
        if let Some(provider) = metadata_interior(input.metadata) {
            output.append(provider.as_bytes())?;
        }
        if let Some((format, reason)) = degraded {
            output.separator(start)?;
            output.append(br#""degraded_response_format":{"from":"#)?;
            output.quoted(format)?;
            output.append(br#","to":"json_object","reason":"#)?;
            output.quoted(reason)?;
            output.append(b"}")?;
        }
        if let Some((tool_choice, reason)) = omitted {
            output.separator(start)?;
            output.append(br#""omitted_tool_choice":{"from":"#)?;
            output.append(tool_choice.as_bytes())?;
            output.append(br#","reason":"#)?;
            output.quoted(reason)?;
            output.append(b"}")?;
        }
        output.append(b"}")?;
    }
    output.append(b"}")
}

pub(super) fn write_chat_role(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), KernelError> {
    output.quoted(chat_role(input.role.ok_or(KernelError::InvalidInput)?))
}

pub(super) fn chat_role(role: &str) -> &'static str {
    match role {
        "assistant" => "assistant",
        "system" | "developer" => "system",
        "tool" => "tool",
        _ => "user",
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
        assert_eq!(deepseek_kernel(input), Err(KernelError::InvalidInput));

        input.operation = DeepSeekKernelOperation::ResponseFormat;
        assert_eq!(deepseek_kernel(input), Err(KernelError::InvalidInput));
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

    #[test]
    fn request_metadata_retains_present_provider_and_original_object_interior() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::RequestMetadata);
        input.extra = Some(r#" { "base" : 1  }"#);
        input.metadata = Some("[]");
        input.content = Some("");
        input.reasoning_content = Some("");
        assert_eq!(deepseek_kernel(input), Err(KernelError::InvalidInput));

        input.name = Some("deepseek-test");
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"base" : 1  ,"prompt_cache_retention":"","deepseek-test":{}}"#,
        );

        input.extra = Some(r#"{"ignored":true} "#);
        input.metadata = None;
        input.reasoning_content = None;
        input.tool_choice = Some(r#" {"name":"lookup"} "#);
        input.arguments = Some("provider shape");
        input.stream = true;
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"deepseek-test":{"omitted_tool_choice":{"from": {"name":"lookup"} ,"reason":"provider shape"}}}"#,
        );
    }

    #[test]
    fn chat_roles_keep_exact_presence_and_developer_alias() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::ChatRole);
        assert_eq!(deepseek_kernel(input), Err(KernelError::InvalidInput));
        input.role = Some("developer");
        assert_eq!(deepseek_kernel(input).unwrap(), br#""system""#);
        input.role = Some(" Developer ");
        assert_eq!(deepseek_kernel(input).unwrap(), br#""user""#);
    }
}
