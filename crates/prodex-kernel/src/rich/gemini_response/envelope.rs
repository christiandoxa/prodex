use crate::KernelError;
use crate::json_scan::{
    output::JsonOutput,
    raw::{array_entries, last_member, nonblank_string, object_spans, string_body},
    root_value_span,
};

use super::{GeminiResponseKernelInput, payload};

pub(super) fn write_conformance(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    let preserves_ids = preserves_response_ids(input.response.unwrap_or_default());
    output.append(if preserves_ids { b"true" } else { b"false" })
}

fn preserves_response_ids(response: &str) -> bool {
    let Some(root) = payload::root_object(response) else {
        return false;
    };
    if last_member(root, "responseId")
        .and_then(string_body)
        .is_none()
    {
        return false;
    }
    let parts = last_member(root, "candidates")
        .and_then(payload::first_candidate)
        .and_then(|candidate| last_member(candidate, "content"))
        .and_then(|content| last_member(content, "parts"));
    let Some(parts) = parts.filter(|parts| parts.starts_with('[')) else {
        return true;
    };
    let Ok(mut parts) = array_entries(parts, 0) else {
        return false;
    };
    parts.all(|part| {
        part.is_ok_and(|part| {
            last_member(part, "functionCall")
                .is_none_or(|call| last_member(call, "id").is_some_and(nonblank_string))
        })
    })
}

pub(super) fn write_normalized(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), KernelError> {
    let raw = input.response.unwrap_or_default();
    let span = root_value_span(raw.as_bytes()).ok_or(KernelError::InvalidInput)?;
    let root = &raw[span];
    let Some(response) = last_member(root, "response") else {
        return output.append(raw.as_bytes());
    };
    let trace_id = last_member(root, "traceId").filter(|trace_id| string_body(trace_id).is_some());
    let (Some(trace_id), Ok(members)) = (trace_id, object_spans(response.as_bytes(), 0)) else {
        return output.append(response.as_bytes());
    };

    output.append(b"{")?;
    let start = output.position();
    for member in members {
        let (key, value) = member?;
        if &response.as_bytes()[key.clone()] != br#""responseId""# {
            output.separator(start)?;
            output.append(&response.as_bytes()[key.start..value.end])?;
        }
    }
    output.separator(start)?;
    output.append(br#""responseId":"#)?;
    output.append(trace_id.as_bytes())?;
    output.append(b"}")
}
