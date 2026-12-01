use std::borrow::Cow;
#[cfg(feature = "runtime-log-mojo")]
use std::collections::BTreeMap;

#[cfg(feature = "runtime-log-mojo")]
use crate::markers::runtime_doctor_marker_is_known;
#[cfg(feature = "runtime-log-mojo")]
use runtime_proxy_crate::{
    runtime_proxy_diagnostic_log_event, runtime_proxy_diagnostic_log_fields,
    runtime_proxy_redact_log_field_value, runtime_proxy_redact_log_text,
};

#[cfg(feature = "runtime-log-mojo")]
const MAX_LOG_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

pub(crate) struct RuntimeDoctorParsedLogLine<'a> {
    line: &'a str,
    json: Option<serde_json::Value>,
}

impl<'a> RuntimeDoctorParsedLogLine<'a> {
    pub(crate) fn new(line: &'a str) -> Self {
        let trimmed = line.trim();
        Self {
            line,
            json: if trimmed.starts_with('{') {
                serde_json::from_str(trimmed).ok()
            } else {
                None
            },
        }
    }

    pub(crate) fn json(&self) -> Option<&serde_json::Value> {
        self.json.as_ref()
    }

    #[cfg(feature = "runtime-log-mojo")]
    pub(crate) fn timestamp(&self) -> Option<String> {
        if let Some(value) = self.json() {
            return value
                .get("timestamp")
                .or_else(|| value.get("ts"))
                .and_then(serde_json::Value::as_str)
                .map(runtime_proxy_redact_log_text);
        }
        runtime_proxy_crate::parse_plain_log_envelope(self.line)
            .timestamp
            .map(runtime_proxy_redact_log_text)
    }

    pub(crate) fn message(&self) -> Cow<'_, str> {
        if let Some(message) = self
            .json()
            .and_then(|value| value.get("message"))
            .and_then(serde_json::Value::as_str)
        {
            return Cow::Borrowed(message);
        }
        let envelope = runtime_proxy_crate::parse_plain_log_envelope(self.line);
        Cow::Borrowed(envelope.message.trim())
    }

    #[cfg(feature = "runtime-log-mojo")]
    pub(crate) fn fields(&self) -> BTreeMap<String, String> {
        let mut fields = runtime_doctor_parse_message_fields(&self.message());
        if let Some(json_fields) = self
            .json()
            .and_then(|value| value.get("fields"))
            .and_then(serde_json::Value::as_object)
        {
            fields.extend(runtime_doctor_json_fields_map(json_fields));
        }
        fields
    }

    #[cfg(feature = "runtime-log-mojo")]
    pub(crate) fn marker_name(&self) -> Option<String> {
        if let Some(event) = self
            .json()
            .and_then(|value| value.get("event"))
            .and_then(serde_json::Value::as_str)
            && runtime_doctor_marker_is_known(event)
        {
            return Some(event.to_string());
        }

        let message = self.message();
        if message.len() > MAX_LOG_MESSAGE_BYTES {
            return None;
        }
        runtime_proxy_diagnostic_log_event(&message)
            .filter(|event| runtime_doctor_marker_is_known(event))
            .or_else(|| {
                message
                    .split(|character: char| {
                        !(character.is_ascii_alphanumeric() || character == '_')
                    })
                    .find(|token| runtime_doctor_marker_is_known(token))
            })
            .map(str::to_owned)
    }
}

#[cfg(feature = "runtime-log-mojo")]
pub(super) fn runtime_doctor_parse_message_fields(message: &str) -> BTreeMap<String, String> {
    if message.len() > MAX_LOG_MESSAGE_BYTES {
        return BTreeMap::new();
    }
    runtime_proxy_diagnostic_log_fields(message)
}

#[cfg(feature = "runtime-log-mojo")]
fn runtime_doctor_json_fields_map(
    json_fields: &serde_json::Map<String, serde_json::Value>,
) -> BTreeMap<String, String> {
    json_fields
        .iter()
        .filter_map(|(key, value)| {
            let value = match value {
                serde_json::Value::String(value) => value.clone(),
                serde_json::Value::Number(value) => value.to_string(),
                serde_json::Value::Bool(value) => value.to_string(),
                _ => return None,
            };
            Some((
                key.clone(),
                runtime_proxy_redact_log_field_value(key, &value),
            ))
        })
        .collect()
}

#[cfg(feature = "runtime-log-mojo")]
pub(super) fn runtime_doctor_chain_event_summary(
    marker: &str,
    fields: &BTreeMap<String, String>,
) -> String {
    let mut summary = marker.to_owned();
    for key in [
        "reason",
        "profile",
        "transport",
        "route",
        "websocket_session",
        "previous_response_id",
        "event",
        "via",
    ] {
        if let Some(value) = fields.get(key) {
            summary.push(' ');
            summary.push_str(key);
            summary.push('=');
            summary.push_str(&runtime_proxy_redact_log_field_value(key, value));
        }
    }
    summary
}

#[cfg(feature = "runtime-log-mojo")]
pub(super) fn runtime_doctor_truncate_line(line: &str) -> String {
    let redacted = runtime_proxy_redact_log_text(line);
    runtime_doctor_truncate_text(redacted.trim(), 160, "…").into_owned()
}

#[cfg(feature = "runtime-log-mojo")]
pub(super) fn runtime_doctor_truncate_text<'a>(
    text: &'a str,
    limit: usize,
    suffix: &str,
) -> Cow<'a, str> {
    // Count the suffix inside the Unicode scalar limit.
    let suffix_chars = suffix.chars().count();
    let Some((prefix_end, _)) = text.char_indices().nth(limit.saturating_sub(suffix_chars)) else {
        return Cow::Borrowed(text);
    };
    if text[prefix_end..].chars().nth(suffix_chars).is_none() {
        return Cow::Borrowed(text);
    }
    Cow::Owned(format!("{}{suffix}", &text[..prefix_end]))
}

#[cfg(all(test, feature = "runtime-log-mojo"))]
mod rendered_log_tests {
    use super::*;

    #[test]
    fn last_marker_line_trims_before_bounding_unicode() {
        let exact = "🧭".repeat(160);
        assert_eq!(runtime_doctor_truncate_line(&format!("  {exact}  ")), exact);

        let line = format!("  {}  ", "🧭".repeat(161));
        assert_eq!(
            runtime_doctor_truncate_line(&line),
            format!("{}…", "🧭".repeat(159))
        );
    }

    #[test]
    fn chain_event_summary_preserves_order_and_redacts_values() {
        let fields = BTreeMap::from([
            ("previous_response_id".to_owned(), "resp-test".to_owned()),
            (
                "reason".to_owned(),
                "Bearer synthetic-test-token".to_owned(),
            ),
            ("profile".to_owned(), "東京".to_owned()),
            ("via".to_owned(), String::new()),
            ("ignored".to_owned(), "other".to_owned()),
        ]);
        let summary = runtime_doctor_chain_event_summary("chain_retried_owner", &fields);
        assert_eq!(
            summary,
            "chain_retried_owner reason=Bearer <redacted> profile=東京 previous_response_id=resp-test via=",
        );
    }
}

#[cfg(all(test, feature = "runtime-log-mojo"))]
mod plain_envelope_tests {
    use super::RuntimeDoctorParsedLogLine;

    #[test]
    fn compiled_mojo_envelope_owns_plain_text_while_json_keeps_precedence() {
        let text =
            RuntimeDoctorParsedLogLine::new("[2026-10-14 10:00:00Z]  selection_pick profile=🧭 ");
        assert_eq!(text.timestamp().as_deref(), Some("2026-10-14 10:00:00Z"));
        assert_eq!(text.message(), "selection_pick profile=🧭");

        let raw = RuntimeDoctorParsedLogLine::new("note]  first] second ");
        assert_eq!(raw.timestamp(), None);
        assert_eq!(raw.message(), "first] second");

        let unclosed = RuntimeDoctorParsedLogLine::new(" [missing");
        assert_eq!(unclosed.timestamp(), None);
        assert_eq!(unclosed.message(), "[missing");

        let json = RuntimeDoctorParsedLogLine::new(
            r#"{"timestamp":"2026-10-14T10:00Z","message":"JSON ] payload"}"#,
        );
        assert_eq!(json.timestamp().as_deref(), Some("2026-10-14T10:00Z"));
        assert_eq!(json.message(), "JSON ] payload");
    }
}
