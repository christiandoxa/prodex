use crate::json_scan::root_value_span;
use crate::{
    KernelError,
    json_scan::raw::{
        array_entries, exact_object, last_member, last_members, object_members, string_body,
    },
};

use super::super::history::validated_nonblank_string;
use super::{
    DeepSeekRequestPolicyOperation, DeepSeekRequestPolicyPlan, request_tools, simple_request,
};

pub(in crate::rich::deepseek) type ShapeIssue<'a> = (i64, Option<&'a str>);

fn tag_only(tag: i64) -> ShapeIssue<'static> {
    (tag, None)
}

fn first_other_key<'a>(object: &'a str, allowed: &str) -> Result<Option<&'a str>, KernelError> {
    for member in object_members(object, 0)? {
        let (key, _) = member?;
        if string_body(key) != Some(allowed) {
            return Ok(Some(key));
        }
    }
    Ok(None)
}

fn request_fields(root: &str) -> Result<ShapeIssue<'_>, KernelError> {
    const DEPRECATED_OR_UNSUPPORTED: [(&str, i64); 9] = [
        ("frequency_penalty", 1),
        ("presence_penalty", 2),
        ("n", 10),
        ("seed", 11),
        ("service_tier", 12),
        ("prediction", 13),
        ("logit_bias", 14),
        ("functions", 15),
        ("function_call", 16),
    ];
    let blockers = last_members(root, DEPRECATED_OR_UNSUPPORTED.map(|(key, _)| key));
    if let Some((_, tag)) = DEPRECATED_OR_UNSUPPORTED
        .into_iter()
        .zip(blockers)
        .find_map(|(field, value)| value.map(|_| field))
    {
        return Ok(tag_only(tag));
    }

    let [
        include,
        store,
        background,
        truncation,
        max_tool_calls,
        text,
        parallel,
        stream,
        stream_options,
        modalities,
        audio,
    ] = last_members(
        root,
        [
            "include",
            "store",
            "background",
            "truncation",
            "max_tool_calls",
            "text",
            "parallel_tool_calls",
            "stream",
            "stream_options",
            "modalities",
            "audio",
        ],
    );
    if include.is_some_and(|value| !value.starts_with('[')) {
        return Ok(tag_only(20));
    }
    if store.is_some_and(|value| !matches!(value, "true" | "false")) {
        return Ok(tag_only(21));
    }
    match background {
        Some("true") => return Ok(tag_only(22)),
        None | Some("false") => {}
        Some(_) => return Ok(tag_only(23)),
    }
    if let Some(value) = truncation {
        match string_body(value) {
            None => return Ok(tag_only(26)),
            Some("auto") => return Ok(tag_only(24)),
            Some("disabled") => {}
            Some(_) => return Ok((25, Some(value))),
        }
    }
    if max_tool_calls.is_some() {
        return Ok(tag_only(27));
    }
    if let Some(text) = text {
        if !text.starts_with('{') {
            return Ok(tag_only(28));
        }
        if let Some(key) = first_other_key(text, "format")? {
            return Ok((29, Some(key)));
        }
    }
    match parallel {
        Some("false") => return Ok(tag_only(30)),
        None | Some("true") => {}
        Some(_) => return Ok(tag_only(31)),
    }
    if let Some(options) = stream_options {
        if !options.starts_with('{') {
            return Ok(tag_only(32));
        }
        if stream != Some("true") {
            return Ok(tag_only(33));
        }
        if let Some(key) = first_other_key(options, "include_usage")? {
            return Ok((34, Some(key)));
        }
        match last_member(options, "include_usage") {
            Some("false") => return Ok(tag_only(35)),
            None | Some("true") => {}
            Some(_) => return Ok(tag_only(36)),
        }
    }
    if let Some(modalities) = modalities {
        if !modalities.starts_with('[') {
            return Ok(tag_only(37));
        }
        if !array_entries(modalities, 0)?.all(|item| item == Ok(r#""text""#)) {
            return Ok(tag_only(38));
        }
    }
    Ok(tag_only(if audio.is_some() { 39 } else { 0 }))
}

fn beta_fields(root: &str) -> ShapeIssue<'_> {
    let [prefix, suffix, prompt] = last_members(root, ["prefix", "suffix", "prompt"]);
    tag_only(match (prefix, suffix, prompt) {
        (Some(_), _, _) => 1,
        (_, Some(_), _) => 2,
        (_, _, Some(_)) => 3,
        _ => 0,
    })
}

fn response_format(root: &str) -> Option<&str> {
    let [format, text] = last_members(root, ["response_format", "text"]);
    format.or_else(|| text.and_then(|text| last_member(text, "format")))
}

fn response_format_shape(root: &str) -> ShapeIssue<'_> {
    let Some(format) = response_format(root) else {
        return tag_only(0);
    };
    let Some(kind) = last_member(format, "type").filter(|kind| validated_nonblank_string(kind))
    else {
        return tag_only(3);
    };
    let tag = match string_body(kind) {
        Some("json_object" | "json_schema" | "json" | "structured_output") => 1,
        Some("text") => 2,
        _ => 4,
    };
    (tag, Some(kind))
}

fn metadata_shape(root: &str) -> ShapeIssue<'_> {
    let fields = last_members(
        root,
        [
            "metadata",
            "client_metadata",
            "prompt_cache_key",
            "prompt_cache_retention",
        ],
    );
    for (tag, (value, opening)) in (1..).zip(fields.into_iter().zip(['{', '{', '"', '"'])) {
        if value.is_some_and(|value| !value.starts_with(opening)) {
            return tag_only(tag);
        }
    }
    if let Some(kind @ (r#""json_schema""# | r#""structured_output""#)) =
        response_format(root).and_then(|format| last_member(format, "type"))
    {
        return (256, Some(kind));
    }
    tag_only(0)
}

fn valid_context_size(value: &str) -> bool {
    matches!(string_body(value), Some("low" | "medium" | "high"))
}

fn positive_integer(token: &str) -> bool {
    let mut nonzero = false;
    for byte in token.bytes() {
        if !byte.is_ascii_digit() {
            return false;
        }
        nonzero |= byte != b'0';
    }
    nonzero
}

fn web_search_options(root: &str) -> Result<ShapeIssue<'_>, KernelError> {
    let [size, allowed, blocked, max_uses, location] = last_members(
        root,
        [
            "search_context_size",
            "allowed_domains",
            "blocked_domains",
            "max_uses",
            "user_location",
        ],
    );
    if size.is_some_and(|value| !valid_context_size(value)) {
        return Ok(tag_only(2));
    }
    for (tag, domains) in [(3, allowed), (5, blocked)] {
        let Some(domains) = domains else {
            continue;
        };
        if !domains.starts_with('[') {
            return Ok(tag_only(tag));
        }
        for domain in array_entries(domains, 0)? {
            if !validated_nonblank_string(domain?) {
                return Ok(tag_only(tag + 1));
            }
        }
    }
    if max_uses.is_some_and(|value| !positive_integer(value)) {
        return Ok(tag_only(7));
    }
    if location.is_some_and(|value| !value.starts_with('{')) {
        return Ok(tag_only(8));
    }
    Ok(tag_only(0))
}

fn web_search_context(root: &str) -> Result<ShapeIssue<'_>, KernelError> {
    if let Some(tools) = last_member(root, "tools").filter(|tools| tools.starts_with('[')) {
        for tool in array_entries(tools, 0)? {
            let [kind, search_context, context] =
                last_members(tool?, ["type", "search_context_size", "context_size"]);
            let is_web = kind
                .and_then(string_body)
                .is_some_and(request_tools::web_search_tool_kind);
            if is_web
                && search_context
                    .or(context)
                    .is_some_and(|value| !valid_context_size(value))
            {
                return Ok(tag_only(1));
            }
        }
    }
    Ok(tag_only(0))
}

pub(super) fn has_json_guidance(input: &str) -> Result<bool, KernelError> {
    let span = root_value_span(input.as_bytes()).ok_or(KernelError::InvalidInput)?;
    let root = &input[span];
    let messages = if root.starts_with('{') {
        last_member(root, "messages")
    } else {
        Some(root)
    };
    let Some(messages) = messages.filter(|messages| messages.starts_with('[')) else {
        return Ok(false);
    };
    for message in array_entries(messages, 0)? {
        let [role, content] = last_members(message?, ["role", "content"]);
        if matches!(role.and_then(string_body), Some("system" | "user"))
            && content.and_then(string_body).is_some_and(|content| {
                content
                    .as_bytes()
                    .windows(4)
                    .any(|word| word.eq_ignore_ascii_case(b"json"))
            })
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn numeric_token(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(|byte| *byte == b'-' || byte.is_ascii_digit())
}

fn primitive_core(root: &str) -> i64 {
    let [
        temperature,
        top_p,
        max_output,
        max_tokens,
        max_completion,
        logprobs,
    ] = last_members(
        root,
        [
            "temperature",
            "top_p",
            "max_output_tokens",
            "max_tokens",
            "max_completion_tokens",
            "logprobs",
        ],
    );
    if temperature.is_some_and(|value| !numeric_token(value)) {
        return 1;
    }
    if top_p.is_some_and(|value| !numeric_token(value)) {
        return 2;
    }
    for (tag, value) in [(3, max_output), (4, max_tokens), (5, max_completion)] {
        if value.is_some_and(|value| !positive_integer(value)) {
            return tag;
        }
    }
    if logprobs.is_some_and(|value| !matches!(value, "true" | "false")) {
        return 6;
    }
    0
}

fn top_logprobs(root: &str) -> i64 {
    let [top, logprobs] = last_members(root, ["top_logprobs", "logprobs"]);
    let Some(top) = top else {
        return 0;
    };
    let mut value = 0;
    for digit in top.bytes() {
        if !digit.is_ascii_digit() {
            return 1;
        }
        value = value * 10 + u32::from(digit - b'0');
        if value > 20 {
            return 2;
        }
    }
    if logprobs == Some("true") { 0 } else { 3 }
}

fn stop_shape(root: &str) -> Result<i64, KernelError> {
    let [stop, snake_case, camel_case] =
        last_members(root, ["stop", "stop_sequences", "stopSequences"]);
    let Some(stop) = stop.or(snake_case).or(camel_case) else {
        return Ok(0);
    };
    if stop.starts_with('"') {
        return Ok(0);
    }
    if !stop.starts_with('[') {
        return Ok(1);
    }
    let mut count = 0;
    let mut invalid_type = false;
    for entry in array_entries(stop, 0)? {
        count += 1;
        invalid_type |= string_body(entry?).is_none();
    }
    Ok(if count > 16 {
        2
    } else if invalid_type {
        3
    } else {
        0
    })
}

pub(in crate::rich::deepseek) fn request_params(root: &str) -> Result<i64, KernelError> {
    let primitive = primitive_core(root);
    if primitive != 0 {
        return Ok(primitive);
    }
    let top = top_logprobs(root);
    if top != 0 {
        return Ok(top + 6);
    }
    let stop = stop_shape(root)?;
    Ok(if stop == 0 { 0 } else { stop + 9 })
}

pub(in crate::rich::deepseek) fn reasoning_shape(
    root: &str,
) -> Result<ShapeIssue<'_>, KernelError> {
    let [reasoning, top_effort] = last_members(root, ["reasoning", "reasoning_effort"]);
    if let Some(reasoning) = reasoning {
        if !reasoning.starts_with('{') {
            return Ok(tag_only(1));
        }
        if let Some(other) = first_other_key(reasoning, "effort")? {
            return Ok((2, Some(other)));
        }
        if let Some(effort) = last_member(reasoning, "effort") {
            return Ok(if effort.starts_with('"') {
                (10, Some(effort))
            } else {
                tag_only(3)
            });
        }
    }
    Ok(match top_effort {
        Some(effort) if effort.starts_with('"') => (10, Some(effort)),
        Some(_) => tag_only(4),
        None => tag_only(0),
    })
}

pub(super) fn reasoning_plan(input: &str) -> Result<DeepSeekRequestPolicyPlan, KernelError> {
    let span = root_value_span(input.as_bytes()).ok_or(KernelError::InvalidInput)?;
    let issue = if span.end == input.len() && input[span.start..].starts_with('{') {
        reasoning_shape(&input[span])?
    } else {
        tag_only(0)
    };
    Ok(plan_from_issue(input, issue))
}

pub(super) fn plan(
    operation: DeepSeekRequestPolicyOperation,
    input: &str,
    flag: bool,
) -> Result<DeepSeekRequestPolicyPlan, KernelError> {
    use DeepSeekRequestPolicyOperation::*;

    let (tag, detail) = if operation == ToolChoice && flag {
        tag_only(0)
    } else {
        let root = exact_object(input).ok_or(KernelError::InvalidInput)?;
        match operation {
            RequestFields => request_fields(root)?,
            BetaFields => beta_fields(root),
            ResponseFormatShape => response_format_shape(root),
            MetadataShape => metadata_shape(root),
            WebSearchOptions => web_search_options(root)?,
            WebSearchContext => web_search_context(root)?,
            ToolChoice => request_tools::tool_choice(root),
            ToolsShape => request_tools::tools_shape(root, flag)?,
            SimpleRequest => tag_only(i64::from(!simple_request::eligible(root, flag))),
            PrimitiveCore => tag_only(primitive_core(root)),
            TopLogprobs => tag_only(top_logprobs(root)),
            Stop => tag_only(stop_shape(root)?),
            ResponsesRequestParams => tag_only(request_params(root)?),
            _ => return Err(KernelError::InvalidInput),
        }
    };
    Ok(plan_from_issue(input, (tag, detail)))
}

fn plan_from_issue(input: &str, (tag, detail): ShapeIssue<'_>) -> DeepSeekRequestPolicyPlan {
    // A detail is always an original key or string token borrowed from the input.
    let (detail_start, detail_end) = detail.map_or((None, None), |detail| {
        let start = detail.as_ptr() as usize - input.as_ptr() as usize;
        (Some(start), Some(start + detail.len()))
    });
    DeepSeekRequestPolicyPlan {
        tag,
        detail_start,
        detail_end,
    }
}

#[cfg(test)]
mod tests {
    use super::super::deepseek_request_policy;
    use super::*;

    #[test]
    fn request_shape_preserves_priority_and_original_key_offsets() {
        use DeepSeekRequestPolicyOperation::RequestFields;
        let body = r#" {"text":{"first\u00e9":null,"second":false},
            "modali\u0074ies": ["image"],"parallel_tool_calls":false}"#;
        let outcome = deepseek_request_policy(RequestFields, body, false, 0).unwrap();
        assert_eq!(outcome.tag, 29);
        assert_eq!(
            &body[outcome.detail_start.unwrap()..outcome.detail_end.unwrap()],
            r#""first\u00e9""#
        );
        assert_eq!(
            deepseek_request_policy(
                RequestFields,
                r#"{"presence_penalty":null,"frequency_penalty":false}"#,
                false,
                0
            )
            .unwrap()
            .tag,
            1,
        );
    }

    #[test]
    fn request_shape_keeps_present_format_barrier_and_metadata_detail() {
        use DeepSeekRequestPolicyOperation::{MetadataShape, ResponseFormatShape};
        let barrier = r#"{"response_format":null,"text":{"format":{"type":"json_schema"}}}"#;
        assert_eq!(
            deepseek_request_policy(ResponseFormatShape, barrier, false, 0)
                .unwrap()
                .tag,
            3
        );
        assert_eq!(
            deepseek_request_policy(MetadataShape, barrier, false, 0)
                .unwrap()
                .tag,
            0
        );
        let body = r#" {"text":{"format":{"type":"structured_output"}}}"#;
        let outcome = deepseek_request_policy(MetadataShape, body, false, 0).unwrap();
        assert_eq!(outcome.tag, 256);
        assert_eq!(
            &body[outcome.detail_start.unwrap()..outcome.detail_end.unwrap()],
            r#""structured_output""#
        );
    }

    #[test]
    fn search_options_keep_lexical_integer_and_domain_priority() {
        use DeepSeekRequestPolicyOperation::WebSearchOptions;
        for (input, tag) in [
            (
                r#"{"max_uses":000184467440737095516160,"allowed_domains":["example.com"]}"#,
                0,
            ),
            (r#"{"max_uses":0000}"#, 7),
            (
                r#"{"search_context_size":null,"allowed_domains":[null]}"#,
                2,
            ),
            (
                r#"{"allowed_domains":["\u3000"],"blocked_domains":{},"max_uses":0}"#,
                4,
            ),
            (
                r#"{"allowed_domains":[],"blocked_domains":["\uG000"],"max_uses":0}"#,
                6,
            ),
        ] {
            assert_eq!(
                deepseek_request_policy(WebSearchOptions, input, false, 0)
                    .unwrap()
                    .tag,
                tag
            );
        }
    }

    #[test]
    fn search_context_keeps_exact_tool_prefix_and_present_size_alias() {
        use DeepSeekRequestPolicyOperation::WebSearchContext;
        let raw = r#"{"tools":[{"type":"web_search_preview_fixture","search_context_size":null,
            "context_size":"high"}]}"#;
        assert_eq!(
            deepseek_request_policy(WebSearchContext, raw, false, 0)
                .unwrap()
                .tag,
            1
        );
        let raw = r#"{"tools":[{"type":"web_search_preview\u005ffixture","context_size":"invalid"},
            {"type":"web_search","context_size":"high"}]}"#;
        assert_eq!(
            deepseek_request_policy(WebSearchContext, raw, false, 0)
                .unwrap()
                .tag,
            0
        );
    }

    #[test]
    fn json_guidance_keeps_literal_case_and_supported_roles() {
        use DeepSeekRequestPolicyOperation::JsonGuidance;
        for (raw, tag) in [
            (
                r#" {"messages":[{"role":"user","content":"A JsOn object"}]} "#,
                1,
            ),
            (r#"[{"role":"system","content":"J\u0053ON"}]"#, 0),
            (
                r#"[{"role":"assistant","content":"JSON"},{"role":"developer","content":"JSON"}]"#,
                0,
            ),
            (r#"[{"role":"system","content":["JSON"]}]"#, 0),
            (r#" {"messages":null} "#, 0),
        ] {
            assert_eq!(
                deepseek_request_policy(JsonGuidance, raw, false, 0)
                    .unwrap()
                    .tag,
                tag
            );
        }
    }

    #[test]
    fn scalar_plans_keep_lexical_overflow_and_stop_count_precedence() {
        use DeepSeekRequestPolicyOperation::{
            PrimitiveCore, ResponsesRequestParams, Stop, TopLogprobs,
        };
        let raw = r#"{"top_logprobs":21.3,"logprobs":true,"temperature":-fixture}"#;
        assert_eq!(
            deepseek_request_policy(PrimitiveCore, raw, false, 0)
                .unwrap()
                .tag,
            0
        );
        assert_eq!(
            deepseek_request_policy(TopLogprobs, raw, false, 0)
                .unwrap()
                .tag,
            2
        );
        assert_eq!(
            deepseek_request_policy(ResponsesRequestParams, raw, false, 0)
                .unwrap()
                .tag,
            8
        );

        let raw = format!(
            r#"{{"stop":[null{}],"stop_sequences":["ignored"]}}"#,
            r#","x""#.repeat(16)
        );
        assert_eq!(
            deepseek_request_policy(Stop, &raw, false, 0).unwrap().tag,
            2
        );
        assert_eq!(
            deepseek_request_policy(ResponsesRequestParams, &raw, false, 0)
                .unwrap()
                .tag,
            11
        );
    }

    #[test]
    fn reasoning_shape_keeps_raw_first_rejection_and_valid_fragment_fallback() {
        use DeepSeekRequestPolicyOperation::ReasoningShape;
        let raw = r#" {"reasoning":{"effort":null,"other\u0031":true},"reasoning_effort":"high"}"#;
        let plan = deepseek_request_policy(ReasoningShape, raw, false, 0).unwrap();
        assert_eq!(plan.tag, 2);
        assert_eq!(
            &raw[plan.detail_start.unwrap()..plan.detail_end.unwrap()],
            r#""other\u0031""#
        );
        assert_eq!(
            deepseek_request_policy(ReasoningShape, "[] ", false, 0)
                .unwrap()
                .tag,
            0
        );
        assert_eq!(
            deepseek_request_policy(ReasoningShape, "{\"reasoning\":false} ", false, 0)
                .unwrap()
                .tag,
            0
        );
    }
}
