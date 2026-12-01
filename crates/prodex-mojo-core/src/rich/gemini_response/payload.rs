use crate::MojoError;
use crate::json_scan::{
    output::JsonOutput,
    raw::{array_entries, nonblank_string, object_members, string_body, trim_start},
    root_value_span, scan_value, skip_whitespace,
};

use super::GeminiResponseKernelInput;

const CANDIDATE_FIELDS: [&str; 8] = [
    "finishReason",
    "finishMessage",
    "safetyRatings",
    "citationMetadata",
    "groundingMetadata",
    "urlContextMetadata",
    "avgLogprobs",
    "logprobsResult",
];

pub(super) fn root_object(response: &str) -> Option<&str> {
    let response = trim_start(response);
    if !response.starts_with('{') {
        return None;
    }
    response.get(root_value_span(response.as_bytes())?)
}

pub(super) fn first_candidate(candidates: &str) -> Option<&str> {
    array_entries(candidates, 0).ok()?.next()?.ok()
}

pub(super) fn fields<'a, const N: usize>(
    object: &'a str,
    names: [&str; N],
) -> [Option<&'a str>; N] {
    let mut selected = [None; N];
    let Ok(members) = object_members(object, 0) else {
        return selected;
    };
    for member in members {
        let Ok((key, value)) = member else {
            return [None; N];
        };
        let key = string_body(key).unwrap_or_default();
        if let Some(index) = names.iter().position(|name| *name == key) {
            selected[index] = Some(value);
        }
    }
    selected
}

pub(super) fn write_raw_usage(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    write_usage(output, trim_start(input.response.unwrap_or_default()))
}

fn write_usage(output: &mut JsonOutput, raw: &str) -> Result<(), MojoError> {
    let [prompt, completion, total, cached, thoughts, tools] = fields(
        raw,
        [
            "promptTokenCount",
            "candidatesTokenCount",
            "totalTokenCount",
            "cachedContentTokenCount",
            "thoughtsTokenCount",
            "toolUsePromptTokenCount",
        ],
    )
    .map(|token| {
        token
            .filter(|token| token.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|token| token.parse::<u64>().ok())
    });
    let prompt = prompt.unwrap_or_default();
    let completion = completion.unwrap_or_default();
    let total = total.unwrap_or_else(|| prompt.saturating_add(completion));

    output.append(br#"{"input_tokens":"#)?;
    output.unsigned(prompt)?;
    output.append(br#","input_tokens_details":{"cached_tokens":"#)?;
    output.unsigned(cached.unwrap_or_default())?;
    output.append(br#","tool_tokens":"#)?;
    output.unsigned(tools.unwrap_or_default())?;
    output.append(br#"},"output_tokens":"#)?;
    output.unsigned(completion)?;
    output.append(br#","output_tokens_details":{"reasoning_tokens":"#)?;
    output.unsigned(thoughts.unwrap_or_default())?;
    output.append(br#"},"total_tokens":"#)?;
    output.unsigned(total)?;
    output.append(b"}")
}

fn candidate_fields(candidates: Option<&str>) -> [Option<&str>; CANDIDATE_FIELDS.len()] {
    let candidate = candidates.and_then(first_candidate).unwrap_or_default();
    fields(candidate, CANDIDATE_FIELDS)
}

pub(super) fn write_raw_metadata(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    let root = root_object(input.response.unwrap_or_default()).unwrap_or_default();
    let [feedback, usage, candidates] =
        fields(root, ["promptFeedback", "usageMetadata", "candidates"]);
    write_metadata(output, feedback, usage, candidate_fields(candidates))
}

fn write_metadata(
    output: &mut JsonOutput,
    feedback: Option<&str>,
    usage: Option<&str>,
    candidate: [Option<&str>; CANDIDATE_FIELDS.len()],
) -> Result<(), MojoError> {
    let root = ["promptFeedback", "usageMetadata"]
        .into_iter()
        .zip([feedback, usage]);
    let candidate = CANDIDATE_FIELDS.into_iter().zip(candidate);
    let mut values = root
        .chain(candidate)
        .filter_map(|(key, token)| {
            token
                .filter(|token| !token.starts_with('n'))
                .map(|token| (key, token))
        })
        .peekable();
    if values.peek().is_none() {
        return output.append(b"null");
    }
    output.append(br#"{"gemini":{"#)?;
    let start = output.position();
    for (key, token) in values {
        output.separator(start)?;
        output.append(b"\"")?;
        output.append(key.as_bytes())?;
        output.append(b"\":")?;
        output.append(token.as_bytes())?;
    }
    output.append(b"}}")
}

fn string_or_null(token: Option<&str>) -> &str {
    token
        .filter(|token| string_body(token).is_some())
        .unwrap_or("null")
}

fn uses_upstream_response_id(current_id: Option<&str>) -> bool {
    current_id.is_some_and(|current| current.starts_with("resp_gemini_"))
}

pub(super) fn write_stream_response_id(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    if !uses_upstream_response_id(input.response_id) {
        return output.append(b"null");
    }
    let root = root_object(input.response.unwrap_or_default()).unwrap_or_default();
    let [response_id, id] = fields(root, ["responseId", "id"]);
    output.append(string_or_null(response_id.or(id)).as_bytes())
}

pub(super) fn write_stream_model(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    let root = root_object(input.response.unwrap_or_default()).unwrap_or_default();
    let [model_version, model] = fields(root, ["modelVersion", "model"]);
    output.append(string_or_null(model_version.or(model)).as_bytes())
}

pub(super) fn write_chunk_metadata(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    let root = root_object(input.response.unwrap_or_default()).unwrap_or_default();
    let [
        response_id,
        id,
        model_version,
        model,
        usage,
        feedback,
        candidates,
    ] = fields(
        root,
        [
            "responseId",
            "id",
            "modelVersion",
            "model",
            "usageMetadata",
            "promptFeedback",
            "candidates",
        ],
    );
    let candidate = candidate_fields(candidates);
    let upstream_id = response_id
        .or(id)
        .filter(|_| uses_upstream_response_id(input.response_id));

    output.append(br#"{"response_id":"#)?;
    output.append(string_or_null(upstream_id).as_bytes())?;
    output.append(br#","model":"#)?;
    output.append(string_or_null(model_version.or(model)).as_bytes())?;
    output.append(br#","usage":"#)?;
    if let Some(usage) = usage {
        write_usage(output, usage)?;
    } else {
        output.append(b"null")?;
    }
    output.append(br#","response_metadata":"#)?;
    write_metadata(output, feedback, usage, candidate)?;
    output.append(br#","finish_reason":"#)?;
    output.append(
        candidate[0]
            .filter(|reason| nonblank_string(reason))
            .unwrap_or("null")
            .as_bytes(),
    )?;
    output.append(b"}")
}

pub(super) fn write_tool_call_ids(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    // The framed list consumes only the interior bytes and skips optional
    // commas between values. Preserve that behavior for malformed fragments.
    let raw = input.response.unwrap_or_default().as_bytes();
    let interior = raw.get(1..raw.len().saturating_sub(1)).unwrap_or_default();
    let mut remaining = skip_whitespace(interior);
    output.append(b"[")?;
    let start = output.position();
    while !remaining.is_empty() {
        let tail = scan_value(remaining, 0).ok_or(MojoError::InvalidInput)?;
        let token = &remaining[..remaining.len() - tail.len()];
        if std::str::from_utf8(token).is_ok_and(nonblank_string) {
            output.separator(start)?;
            output.append(token)?;
        }
        remaining = skip_whitespace(tail);
        if let Some(tail) = remaining.strip_prefix(b",") {
            remaining = skip_whitespace(tail);
        }
    }
    output.append(b"]")
}
