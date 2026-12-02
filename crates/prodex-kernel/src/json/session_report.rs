//! Session display and repair projections over original JSON tokens.
use super::SessionReportMetadataPlan;
use crate::KernelError;
use crate::json_scan::{
    consume_unicode_unit, escaped_char,
    raw::{last_member, string_body, trim_start},
    scan_value, skip_whitespace,
};

/// Metadata and numeric-timestamp decisions for one raw session JSON object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionReportUpdatePlan {
    pub metadata: SessionReportMetadataPlan,
    pub update_resume_id: Option<(usize, usize)>,
    pub numeric_timestamp: Option<i64>,
    pub starts_rollout_metadata: bool,
    pub repair_timestamp: Option<(usize, usize)>,
    pub repair_cwd: Option<(usize, usize)>,
    pub repair_model_provider: Option<(usize, usize)>,
}

pub fn session_report_update_json(raw: &str) -> Result<SessionReportUpdatePlan, KernelError> {
    let input = trim_start(raw);
    let tail = scan_value(input.as_bytes(), 0).ok_or(KernelError::InvalidInput)?;
    if !input.starts_with('{') || !skip_whitespace(tail).is_empty() {
        return Err(KernelError::InvalidInput);
    }
    let root = Some(&input[..input.len() - tail.len()]);
    let payload = object_field(root, "payload");
    let metadata = object_field(root, "metadata");
    let payload_metadata = object_field(payload, "metadata");
    let span = |token: Option<&str>| {
        let token = token?;
        // All selected tokens are slices of the original input.
        let start = token.as_ptr() as usize - raw.as_ptr() as usize;
        Some((start, start + token.len()))
    };
    let record_type = field(root, "type").and_then(string_body);
    let type_class = match record_type {
        None => 0,
        Some("session_meta") => 1,
        Some("turn_context") => 2,
        Some(_) => 3,
    };
    let resume_id = span(first_nonblank(&[
        (payload, "id"),
        (payload, "session_id"),
        (root, "id"),
        (root, "session_id"),
    ]));
    let (model, effort) = if type_class == 2 {
        (
            span(first_nonblank(&[(payload, "model"), (root, "model")])),
            span(first_nonblank(&[
                (payload, "effort"),
                (payload, "reasoning_effort"),
                (root, "effort"),
                (root, "reasoning_effort"),
            ])),
        )
    } else {
        (None, None)
    };

    let thread_name = span(first_nonblank(&[
        (payload, "thread_name"),
        (payload, "title"),
        (payload_metadata, "thread_name"),
        (root, "thread_name"),
        (root, "title"),
        (metadata, "thread_name"),
    ]));
    let cwd = span(first_nonblank(&[
        (payload, "cwd"),
        (payload_metadata, "cwd"),
        (payload, "workdir"),
        (root, "cwd"),
        (metadata, "cwd"),
        (root, "workdir"),
    ]));
    let updated_at = span(first_nonblank(&[
        (root, "updated_at"),
        (root, "timestamp"),
        (payload, "updated_at"),
        (payload, "timestamp"),
    ]));
    let spawn = |object| {
        let source = object_field(object, "source");
        let subagent = object_field(source, "subagent");
        object_field(subagent, "thread_spawn")
    };
    let parent_thread_id = span(first_nonblank(&[
        (spawn(payload), "parent_thread_id"),
        (spawn(root), "parent_thread_id"),
        (payload, "parent_thread_id"),
        (root, "parent_thread_id"),
    ]));
    let model_provider = span(first_nonblank(&[
        (payload, "model_provider"),
        (payload_metadata, "model_provider"),
        (root, "model_provider"),
        (metadata, "model_provider"),
    ]));
    let numeric_timestamp = if updated_at.is_none() {
        [
            (root, "updated_at"),
            (root, "ts"),
            (root, "timestamp"),
            (payload, "updated_at"),
            (payload, "ts"),
            (payload, "timestamp"),
        ]
        .into_iter()
        .find_map(|(object, key)| field(object, key)?.parse::<i64>().ok())
    } else {
        None
    };
    let starts_rollout_metadata = field(root, "timestamp").and_then(string_body).is_some()
        && record_type.is_some_and(|kind| decoded_equals(kind, "session_meta"))
        && ["id", "timestamp", "cwd", "originator", "cli_version"]
            .into_iter()
            .all(|key| field(payload, key).and_then(string_body).is_some());
    Ok(SessionReportUpdatePlan {
        metadata: SessionReportMetadataPlan {
            type_class,
            resume_id,
            model,
            effort,
            thread_name,
            cwd,
            updated_at,
            parent_thread_id,
            model_provider,
        },
        update_resume_id: if type_class <= 1 { resume_id } else { None },
        numeric_timestamp,
        starts_rollout_metadata,
        repair_timestamp: span(first_nonblank(&[
            (root, "timestamp"),
            (payload, "timestamp"),
        ])),
        repair_cwd: span(first_nonblank(&[(payload, "cwd"), (root, "cwd")])),
        repair_model_provider: span(first_nonblank(&[
            (payload, "model_provider"),
            (root, "model_provider"),
        ])),
    })
}

pub fn session_report_metadata_json(raw: &str) -> Result<SessionReportMetadataPlan, KernelError> {
    Ok(session_report_update_json(raw)?.metadata)
}

fn field<'a>(object: Option<&'a str>, key: &str) -> Option<&'a str> {
    last_member(object?, key)
}

fn object_field<'a>(object: Option<&'a str>, key: &str) -> Option<&'a str> {
    field(object, key).filter(|value| value.starts_with('{'))
}

fn first_nonblank<'a>(fields: &[(Option<&'a str>, &str)]) -> Option<&'a str> {
    fields.iter().find_map(|&(object, key)| {
        let token = field(object, key)?;
        let mut body = string_body(token)?;
        while !body.is_empty() {
            let (codepoint, tail) = next_string_codepoint(body)?;
            // Legacy session scans treat each escaped UTF-16 unit separately.
            if char::from_u32(codepoint).is_none_or(|value| !value.is_whitespace()) {
                return Some(token);
            }
            body = tail;
        }
        None
    })
}

fn decoded_equals(mut body: &str, expected: &str) -> bool {
    for expected_byte in expected.bytes() {
        let Some((codepoint, tail)) = next_string_codepoint(body) else {
            return false;
        };
        if codepoint != u32::from(expected_byte) {
            return false;
        }
        body = tail;
    }
    body.is_empty()
}

fn next_string_codepoint(body: &str) -> Option<(u32, &str)> {
    if let Some(escaped) = body.strip_prefix('\\') {
        if let Some(unicode) = escaped.strip_prefix('u') {
            let (unit, tail) = consume_unicode_unit(unicode.as_bytes())?;
            return Some((u32::from(unit), &unicode[unicode.len() - tail.len()..]));
        }
        let (value, tail) = escaped_char(escaped.as_bytes())?;
        return Some((value as u32, &escaped[escaped.len() - tail.len()..]));
    }
    let value = body.chars().next()?;
    Some((value as u32, &body[value.len_utf8()..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_plan_uses_raw_json_precedence_for_id_and_numeric_timestamp() {
        let raw =
            r#"{"type":"session_meta","updated_at":123,"ts":456,"payload":{"id":"session-one"}}"#;
        let plan = session_report_update_json(raw).unwrap();
        assert_eq!(plan.metadata.type_class, 1);
        assert_eq!(plan.update_resume_id, plan.metadata.resume_id);
        assert_eq!(plan.numeric_timestamp, Some(123));
        let (start, end) = plan.metadata.resume_id.unwrap();
        assert_eq!(&raw[start..end], r#""session-one""#);
    }

    #[test]
    fn raw_metadata_preserves_string_precedence_and_unicode_trim_contract() {
        let raw = r#"{"type":"turn_context","model":" root ","payload":{"model":" payload ","effort":" high ","metadata":{"thread_name":" nested "}},"thread_name":" root-name ","timestamp":"1970-01-01T01:00:00+01:00","model_provider":"prodex-openai"}"#;
        let plan = session_report_update_json(raw).unwrap();
        let token = |span: Option<(usize, usize)>| span.map(|(start, end)| &raw[start..end]);
        assert_eq!(plan.metadata.type_class, 2);
        assert_eq!(token(plan.metadata.model), Some(r#"" payload ""#));
        assert_eq!(token(plan.metadata.effort), Some(r#"" high ""#));
        assert_eq!(token(plan.metadata.thread_name), Some(r#"" nested ""#));
        assert_eq!(
            token(plan.metadata.updated_at),
            Some(r#""1970-01-01T01:00:00+01:00""#)
        );
        assert_eq!(
            token(plan.metadata.model_provider),
            Some(r#""prodex-openai""#)
        );
        assert_eq!(plan.numeric_timestamp, None);
    }

    #[test]
    fn raw_repair_keeps_legacy_scalars_and_the_last_literal_key() {
        let raw = concat!(
            " \t",
            r#"{"type":"\u0073ession_meta","updated_at":+17,"timestamp":0,"payload":{"id":"first","id":"last","\u0069d":"escaped","title":"\u2003","metadata":{"thread_name":" fallback"}}}"#,
            "\r\n",
        );
        let plan = session_report_update_json(raw).unwrap();
        let token = |span: Option<(usize, usize)>| span.map(|(start, end)| &raw[start..end]);
        assert_eq!(plan.metadata.type_class, 3);
        assert_eq!(token(plan.metadata.resume_id), Some(r#""last""#));
        assert_eq!(token(plan.metadata.thread_name), Some(r#"" fallback""#));
        assert_eq!(plan.update_resume_id, None);
        assert_eq!(plan.numeric_timestamp, Some(17));
    }

    #[test]
    fn raw_repair_checks_selected_string_prefixes_without_reparsing_tokens() {
        let raw =
            r#"{"cwd":"\q","workdir":"/home/test-user","payload":{"id":"x\q","title":"\uD800"}}"#;
        let plan = session_report_update_json(raw).unwrap();
        let token = |span: Option<(usize, usize)>| span.map(|(start, end)| &raw[start..end]);
        assert_eq!(token(plan.update_resume_id), Some(r#""x\q""#));
        assert_eq!(token(plan.metadata.thread_name), Some(r#""\uD800""#));
        assert_eq!(token(plan.metadata.cwd), Some(r#""/home/test-user""#));
        assert_eq!(plan.repair_cwd, None);
        assert_eq!(
            session_report_update_json("[]"),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            session_report_update_json(r#"{"payload":{},}"#),
            Err(KernelError::InvalidInput)
        );
    }
}
