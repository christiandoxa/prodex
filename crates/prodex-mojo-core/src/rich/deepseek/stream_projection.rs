use crate::{
    MojoError,
    json_scan::{
        output::JsonOutput,
        raw::{last_member, last_members, string_body},
        root_value_span,
    },
};

use super::DeepSeekKernelInput;

fn exact_object(input: Option<&str>) -> Result<&str, MojoError> {
    let input = input.ok_or(MojoError::InvalidInput)?;
    let span = root_value_span(input.as_bytes()).ok_or(MojoError::InvalidInput)?;
    if span.end != input.len() || !input[span.start..].starts_with('{') {
        return Err(MojoError::InvalidInput);
    }
    Ok(&input[span])
}

fn append_members<const N: usize>(
    output: &mut JsonOutput,
    start: usize,
    keys: [&str; N],
    values: [Option<&str>; N],
) -> Result<(), MojoError> {
    for (key, value) in keys.into_iter().zip(values) {
        if let Some(value) = value {
            output.separator(start)?;
            output.quoted(key)?;
            output.append(b":")?;
            output.append(value.as_bytes())?;
        }
    }
    Ok(())
}

pub(super) fn write_tool_call_delta(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let source = exact_object(input.input)?;
    let [index, id, function, extra] =
        last_members(source, ["index", "id", "function", "extra_content"]);
    let [name, arguments] = last_members(function.unwrap_or_default(), ["name", "arguments"]);
    let signature = extra
        .and_then(|extra| last_member(extra, "google"))
        .and_then(|google| last_member(google, "thought_signature"));

    output.append(b"{")?;
    let start = output.position();
    append_members(
        output,
        start,
        ["index", "id", "name", "arguments", "thought_signature"],
        [Some(index.unwrap_or("0")), id, name, arguments, signature],
    )?;
    output.append(b"}")
}

fn write_object<const N: usize>(
    output: &mut JsonOutput,
    keys: [&str; N],
    values: [Option<&str>; N],
) -> Result<(), MojoError> {
    output.append(b"{")?;
    let start = output.position();
    append_members(output, start, keys, values)?;
    output.append(b"}")
}

pub(super) fn write_chunk_metadata(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let source = exact_object(input.input)?;
    let keys = ["model", "created", "system_fingerprint", "usage"];
    write_object(output, keys, last_members(source, keys))
}

pub(super) fn write_choice_metadata(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let source = exact_object(input.input)?;
    let keys = ["logprobs", "finish_reason"];
    write_object(output, keys, last_members(source, keys))
}

pub(super) fn write_choice_delta(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let source = exact_object(input.input)?;
    let keys = [
        "reasoning_content",
        "refusal",
        "annotations",
        "content",
        "tool_calls",
    ];
    let mut values = last_members(last_member(source, "delta").unwrap_or_default(), keys);
    // Empty text fields are omitted while other raw tokens keep their presence.
    for index in [0, 1, 3] {
        if values[index] == Some(r#""""#) {
            values[index] = None;
        }
    }
    write_object(output, keys, values)
}

pub(super) fn write_response_metadata(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    enum Member<'a> {
        Raw(&'a str),
        String(&'a str),
    }

    let role = input
        .role
        .filter(|role| !role.is_empty())
        .ok_or(MojoError::InvalidInput)?;
    let members = [
        ("logprobs", input.metadata.map(Member::Raw)),
        (
            "reasoning_content",
            input.reasoning_content.map(Member::String),
        ),
        ("refusal", input.content.map(Member::String)),
        ("annotations", input.item.map(Member::Raw)),
        ("finish_reason", input.name.map(Member::String)),
        ("system_fingerprint", input.signature.map(Member::String)),
    ];
    if members.iter().all(|(_, value)| value.is_none()) {
        return output.append(b"null");
    }
    if [input.metadata, input.item]
        .into_iter()
        .flatten()
        .any(|value| root_value_span(value.as_bytes()).is_none())
    {
        return Err(MojoError::InvalidInput);
    }

    output.append(b"{")?;
    output.quoted(role)?;
    output.append(b":{")?;
    let start = output.position();
    for (key, value) in members {
        let Some(value) = value else {
            continue;
        };
        output.separator(start)?;
        output.quoted(key)?;
        output.append(b":")?;
        match value {
            Member::Raw(value) => output.append(value.as_bytes())?,
            Member::String(value) => output.quoted(value)?,
        }
    }
    output.append(b"}}")
}

fn signed_integer(token: &str) -> bool {
    let digits = token.strip_prefix('-').unwrap_or(token);
    (1..=19).contains(&digits.len())
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && token.parse::<i64>().is_ok()
}

pub(super) fn write_error(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let Some(input) = input.input else {
        return output.append(b"null");
    };
    let span = root_value_span(input.as_bytes()).ok_or(MojoError::InvalidInput)?;
    if span.end != input.len() {
        return output.append(b"null");
    }
    let source = &input[span];
    let (code, message) = if source.starts_with('{') {
        let [kind, code, message, detail] =
            last_members(source, ["type", "code", "message", "detail"]);
        (
            kind.or(code),
            message
                .or(detail)
                .filter(|text| string_body(text).is_some()),
        )
    } else {
        (None, string_body(source).map(|_| source))
    };
    output.append(br#"{"code":"#)?;
    if let Some(code) = code.filter(|code| string_body(code).is_some()) {
        output.append(code.as_bytes())?;
    } else if let Some(code) = code.filter(|code| signed_integer(code)) {
        output.quoted(code)?;
    } else {
        output.append(br#""provider_stream_error""#)?;
    }
    output.append(br#","message":"#)?;
    output.append(
        message
            .unwrap_or(r#""Provider stream returned an embedded error""#)
            .as_bytes(),
    )?;
    output.append(b"}")
}
