use crate::{
    MojoError,
    json_scan::{
        consume_literal_codepoint, consume_unicode_unit,
        output::JsonOutput,
        raw::{array_entries, last_member, last_members, string_body, unsigned_integer},
        root_value_span,
    },
};

use super::{super::response_items, DeepSeekKernelInput};

fn write_usage_metadata(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    for (key, value) in [
        (br#","usage":"#.as_slice(), input.usage),
        (br#","metadata":"#.as_slice(), input.metadata),
    ] {
        if let Some(value) = value {
            output.append(key)?;
            output.append(value.as_bytes())?;
        }
    }
    Ok(())
}

pub(super) fn write_stream_response(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    output.append(br#"{"id":"#)?;
    output.quoted(input.response_id.unwrap_or_default())?;
    output.append(br#","output":"#)?;
    output.append(input.output.unwrap_or_default().as_bytes())?;
    if let Some(model) = input.model {
        output.append(br#","model":"#)?;
        output.quoted(model)?;
    }
    write_usage_metadata(output, input)?;
    output.append(b"}")
}

pub(super) fn write_buffered_response(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    output.append(br#"{"id":"#)?;
    output.quoted(input.response_id.unwrap_or_default())?;
    output.append(br#","object":"response","created_at":"#)?;
    output.unsigned(input.created_at)?;
    output.append(br#","model":"#)?;
    output.quoted(input.model.unwrap_or_default())?;
    output.append(br#","output":"#)?;
    output.append(input.output.unwrap_or_default().as_bytes())?;
    if input.error_code.is_some() || input.error_message.is_some() {
        output.append(br#","status":"failed","error":{"code":"#)?;
        output.quoted(input.error_code.unwrap_or_default())?;
        output.append(br#","message":"#)?;
        output.quoted(input.error_message.unwrap_or_default())?;
        output.append(b"}")?;
    }
    write_usage_metadata(output, input)?;
    output.append(b"}")
}

pub(super) fn write_chat_assistant(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    output.append(br#"{"role":"assistant","content":"#)?;
    if let Some(content) = input.content {
        output.quoted(content)?;
    } else if input.tool_calls.is_some() {
        output.append(br#""""#)?;
    } else {
        output.append(b"null")?;
    }
    if let Some(reasoning) = input.reasoning_content {
        output.append(br#","reasoning_content":"#)?;
        output.quoted(reasoning)?;
    }
    if let Some(tool_calls) = input.tool_calls {
        output.append(br#","tool_calls":"#)?;
        output.append(tool_calls.as_bytes())?;
    }
    output.append(b"}")
}

pub(super) fn write_output_text(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    response_items::write_message(output, Some(input.delta.unwrap_or_default()), "")
}

// DeepSeek tests individual Unicode units and preserves the original escape bytes.
fn metadata_nonblank(token: &str) -> bool {
    let Some(mut bytes) = string_body(token).map(str::as_bytes) else {
        return false;
    };
    while !bytes.is_empty() {
        let next = if let Some(escaped) = bytes.strip_prefix(b"\\") {
            let Some((&kind, tail)) = escaped.split_first() else {
                return false;
            };
            if kind == b'u' && tail.len() >= 4 {
                consume_unicode_unit(tail).map(|(unit, rest)| (u32::from(unit), rest))
            } else {
                let codepoint = match kind {
                    b'n' => 10,
                    b'r' => 13,
                    b't' => 9,
                    b'f' => 12,
                    _ => u32::from(kind),
                };
                Some((codepoint, tail))
            }
        } else {
            consume_literal_codepoint(bytes)
        };
        let Some((codepoint, tail)) = next else {
            return false;
        };
        if !char::from_u32(codepoint).is_some_and(char::is_whitespace) {
            return true;
        }
        bytes = tail;
    }
    false
}

pub(super) fn write_response_metadata(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let source = input.response.ok_or(MojoError::InvalidInput)?;
    let span = root_value_span(source.as_bytes()).ok_or(MojoError::InvalidInput)?;
    if span.end != source.len() || !source[span.start..].starts_with('{') {
        return Err(MojoError::InvalidInput);
    }
    let [choices, fingerprint] = last_members(&source[span], ["choices", "system_fingerprint"]);
    let choice = choices
        .and_then(|choices| array_entries(choices, 0).ok()?.next()?.ok())
        .unwrap_or_default();
    let [message, finish, logprobs] =
        last_members(choice, ["message", "finish_reason", "logprobs"]);
    let [annotations, reasoning, refusal] = last_members(
        message.unwrap_or_default(),
        ["annotations", "reasoning_content", "refusal"],
    );
    let fields = [
        (
            "annotations",
            annotations.filter(|value| value.starts_with('[') && value.len() > 2),
        ),
        (
            "finish_reason",
            finish.filter(|value| string_body(value).is_some()),
        ),
        ("logprobs", logprobs.filter(|value| *value != "null")),
        (
            "reasoning_content",
            reasoning.filter(|value| metadata_nonblank(value)),
        ),
        ("refusal", refusal.filter(|value| metadata_nonblank(value))),
        (
            "system_fingerprint",
            fingerprint.filter(|value| metadata_nonblank(value)),
        ),
    ];
    if fields.iter().all(|(_, value)| value.is_none()) {
        return output.append(b"null");
    }
    output.append(br#"{"deepseek":{"#)?;
    let start = output.position();
    for (key, value) in fields {
        if let Some(value) = value {
            output.separator(start)?;
            output.quoted(key)?;
            output.append(b":")?;
            output.append(value.as_bytes())?;
        }
    }
    output.append(b"}}")
}

pub(super) fn write_response_usage(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let source = input.usage.ok_or(MojoError::InvalidInput)?;
    let span = root_value_span(source.as_bytes()).ok_or(MojoError::InvalidInput)?;
    let root = if span.end == source.len() {
        &source[span]
    } else {
        ""
    };
    let [prompt, completion, total, cache_hit, cache_miss, details] = last_members(
        root,
        [
            "prompt_tokens",
            "completion_tokens",
            "total_tokens",
            "prompt_cache_hit_tokens",
            "prompt_cache_miss_tokens",
            "completion_tokens_details",
        ],
    );
    let prompt = prompt.and_then(unsigned_integer).unwrap_or_default();
    let completion = completion.and_then(unsigned_integer).unwrap_or_default();
    let total = total
        .and_then(unsigned_integer)
        .unwrap_or_else(|| prompt.saturating_add(completion));
    let cache_hit = cache_hit.and_then(unsigned_integer);
    let cache_miss = cache_miss.and_then(unsigned_integer);
    let reasoning = details
        .and_then(|details| last_member(details, "reasoning_tokens"))
        .and_then(unsigned_integer);

    output.append(br#"{"input_tokens":"#)?;
    output.unsigned(prompt)?;
    output.append(br#","output_tokens":"#)?;
    output.unsigned(completion)?;
    output.append(br#","total_tokens":"#)?;
    output.unsigned(total)?;
    if let Some(cache_hit) = cache_hit {
        output.append(br#","input_tokens_details":{"cached_tokens":"#)?;
        output.unsigned(cache_hit)?;
        output.append(b"}")?;
    }
    if let Some(reasoning) = reasoning {
        output.append(br#","output_tokens_details":{"reasoning_tokens":"#)?;
        output.unsigned(reasoning)?;
        output.append(b"}")?;
    }
    if cache_hit.is_some() || cache_miss.is_some() {
        let role = input.role.ok_or(MojoError::InvalidInput)?;
        output.append(br#","metadata":{"#)?;
        output.quoted(role)?;
        output.append(br#":{"prompt_cache_hit_tokens":"#)?;
        output.unsigned(cache_hit.unwrap_or_default())?;
        output.append(br#","prompt_cache_miss_tokens":"#)?;
        output.unsigned(cache_miss.unwrap_or_default())?;
        output.append(b"}}")?;
    }
    output.append(b"}")
}

#[cfg(test)]
mod tests {
    use super::super::{DEEPSEEK_KERNEL_MAX_BYTES, DeepSeekKernelOperation, deepseek_kernel};
    use super::*;
    use crate::MojoIssue;

    #[test]
    fn buffered_response_keeps_error_order_and_only_output_uses_large_view_limit() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::BufferedResponse);
        input.created_at = u64::MAX;
        input.response_id = Some("resp");
        input.output = Some(" [1] ");
        input.error_message = Some("fixture");
        input.usage = Some("null");
        input.metadata = Some("{}");
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"id":"resp","object":"response","created_at":18446744073709551615,"model":"","output": [1] ,"status":"failed","error":{"code":"","message":"fixture"},"usage":null,"metadata":{}}"#,
        );

        let extra = "x".repeat(DEEPSEEK_KERNEL_MAX_BYTES + 1);
        input.extra = Some(&extra);
        assert_eq!(
            deepseek_kernel(input),
            Err(MojoError::Structured(MojoIssue {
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

    #[test]
    fn buffered_metadata_preserves_lexical_arrays_and_legacy_escapes() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::ResponseMetadata);
        input.response = Some(
            r#"{"choices":[{"finish_reason":"","logprobs":false,"message":{"annotations":[ ],"reasoning_content":"\u0020","refusal":"\q"}}],"system_fingerprint":"\uD800"}"#,
        );
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"deepseek":{"annotations":[ ],"finish_reason":"","logprobs":false,"refusal":"\q","system_fingerprint":"\uD800"}}"#,
        );

        input.response = Some("{} ");
        assert_eq!(deepseek_kernel(input), Err(MojoError::InvalidInput));
    }
}
