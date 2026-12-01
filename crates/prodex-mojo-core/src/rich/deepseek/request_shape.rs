use crate::{
    MojoError,
    json_scan::raw::{
        array_entries, exact_object, last_member, last_members, object_members, string_body,
    },
};

use super::super::history::validated_nonblank_string;
use super::{DeepSeekRequestPolicyOperation, DeepSeekRequestPolicyPlan};

type ShapeIssue<'a> = (i64, Option<&'a str>);

fn tag_only(tag: i64) -> ShapeIssue<'static> {
    (tag, None)
}

fn first_other_key<'a>(object: &'a str, allowed: &str) -> Result<Option<&'a str>, MojoError> {
    for member in object_members(object, 0)? {
        let (key, _) = member?;
        if string_body(key) != Some(allowed) {
            return Ok(Some(key));
        }
    }
    Ok(None)
}

fn request_fields(root: &str) -> Result<ShapeIssue<'_>, MojoError> {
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

pub(super) fn plan(
    operation: DeepSeekRequestPolicyOperation,
    input: &str,
) -> Result<DeepSeekRequestPolicyPlan, MojoError> {
    use DeepSeekRequestPolicyOperation::*;

    let root = exact_object(input).ok_or(MojoError::InvalidInput)?;
    let (tag, detail) = match operation {
        RequestFields => request_fields(root)?,
        BetaFields => beta_fields(root),
        ResponseFormatShape => response_format_shape(root),
        MetadataShape => metadata_shape(root),
        _ => return Err(MojoError::InvalidInput),
    };
    // A detail is always an original key or string token borrowed from the input.
    let (detail_start, detail_end) = detail.map_or((None, None), |detail| {
        let start = detail.as_ptr() as usize - input.as_ptr() as usize;
        (Some(start), Some(start + detail.len()))
    });
    Ok(DeepSeekRequestPolicyPlan {
        tag,
        detail_start,
        detail_end,
    })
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
}
