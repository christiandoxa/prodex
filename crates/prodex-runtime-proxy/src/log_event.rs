mod parse;
use parse::{LogToken, LogTokens};
pub use parse::{PlainLogEnvelope, log_tail_boundary, parse_plain_log_envelope};

use std::borrow::Cow;
use std::collections::BTreeMap;

use redaction::{redaction_key_looks_sensitive, redaction_redact_secret_like_text};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeProxyLogField<'a> {
    key: Cow<'a, str>,
    value: Cow<'a, str>,
}

impl<'a> RuntimeProxyLogField<'a> {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn value(&self) -> &str {
        &self.value
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeProxyLogEvent<'a> {
    event: Cow<'a, str>,
    fields: Vec<RuntimeProxyLogField<'a>>,
}

impl<'a> RuntimeProxyLogEvent<'a> {
    pub fn new(
        event: impl Into<Cow<'a, str>>,
        fields: impl IntoIterator<Item = RuntimeProxyLogField<'a>>,
    ) -> Self {
        Self {
            event: event.into(),
            fields: fields.into_iter().collect(),
        }
    }

    pub fn event(&self) -> &str {
        &self.event
    }

    pub fn fields(&self) -> &[RuntimeProxyLogField<'a>] {
        &self.fields
    }

    pub fn fields_map(&self) -> BTreeMap<String, String> {
        runtime_proxy_log_fields_to_map(&self.fields)
    }

    pub fn render_message(&self) -> String {
        const MAX_FIELDS: usize = 65_536;
        const MAX_MESSAGE_BYTES: usize = 64 * 1024 * 1024;

        let mut message = runtime_proxy_redact_log_text(&self.event);
        assert!(
            message.len() <= MAX_MESSAGE_BYTES,
            "structured log message exceeds byte bounds"
        );
        let mut field_count = 0;
        for field in &self.fields {
            let key = runtime_proxy_sanitize_log_fragment(field.key());
            let policy =
                prodex_mojo_core::log::structured_log_message_field_policy(&key, field.value())
                    .expect("Mojo structured-log message field policy returned invalid output");
            if policy.skip {
                continue;
            }
            let value = runtime_proxy_format_log_field_value_with_policy(
                field.key(),
                field.value(),
                policy,
            );
            field_count += 1;
            let separator = !message.is_empty();
            let field_bytes = key
                .len()
                .saturating_add(value.len())
                .saturating_add(1 + usize::from(separator));
            assert!(
                field_count <= MAX_FIELDS
                    && message.len().saturating_add(field_bytes) <= MAX_MESSAGE_BYTES,
                "structured log message exceeds field or byte bounds"
            );
            if separator {
                message.push(' ');
            }
            message.push_str(&key);
            message.push('=');
            message.push_str(&value);
        }
        message
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeProxyParsedLogMessage {
    event: Option<String>,
    fields: Vec<RuntimeProxyLogField<'static>>,
}

impl RuntimeProxyParsedLogMessage {
    pub fn event(&self) -> Option<&str> {
        self.event.as_deref()
    }

    pub fn fields(&self) -> &[RuntimeProxyLogField<'static>] {
        &self.fields
    }

    pub fn fields_map(&self) -> BTreeMap<String, String> {
        runtime_proxy_log_fields_to_map(&self.fields)
    }

    pub fn into_event(self) -> Option<RuntimeProxyLogEvent<'static>> {
        self.event.map(|event| RuntimeProxyLogEvent {
            event: Cow::Owned(event),
            fields: self.fields,
        })
    }
}

pub fn runtime_proxy_log_field<'a>(
    key: &'a str,
    value: impl Into<Cow<'a, str>>,
) -> RuntimeProxyLogField<'a> {
    RuntimeProxyLogField {
        key: Cow::Borrowed(key),
        value: value.into(),
    }
}

pub fn runtime_proxy_identifier_hash(value: Option<&str>) -> String {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(crate::smart_context_hash_text)
        .unwrap_or_else(|| "none".to_string())
}

pub fn runtime_proxy_structured_log_message<'a>(
    event: &str,
    fields: impl IntoIterator<Item = RuntimeProxyLogField<'a>>,
) -> String {
    RuntimeProxyLogEvent::new(Cow::Owned(event.to_string()), fields).render_message()
}

pub fn runtime_proxy_parse_log_message(message: &str) -> RuntimeProxyParsedLogMessage {
    let mut parsed = RuntimeProxyParsedLogMessage {
        event: None,
        fields: Vec::new(),
    };
    for token in LogTokens::new(message) {
        match token {
            LogToken::Word(word) if parsed.event.is_none() => parsed.event = Some(word.to_string()),
            LogToken::Word(_) => {}
            LogToken::Field { key, value } => parsed.fields.push(RuntimeProxyLogField {
                key: Cow::Owned(key.to_string()),
                value: Cow::Owned(runtime_proxy_parse_log_field_value(value)),
            }),
        }
    }
    parsed
}

pub fn runtime_proxy_parse_log_event(message: &str) -> Option<RuntimeProxyLogEvent<'static>> {
    runtime_proxy_parse_log_message(message).into_event()
}

pub fn runtime_proxy_log_fields(message: &str) -> BTreeMap<String, String> {
    runtime_proxy_parse_log_message(message).fields_map()
}

/// Replaces terminal control characters and redacts secret-like text in a log fragment.
pub fn runtime_proxy_redact_log_text(value: &str) -> String {
    let sanitized = prodex_mojo_core::log::structured_log_sanitize(value)
        .expect("Mojo structured-log sanitization returned invalid output");
    redaction_redact_secret_like_text(&sanitized.value)
}

/// Applies the structured-log redaction policy without adding field-value quotes.
pub fn runtime_proxy_redact_log_field_value(key: &str, value: &str) -> String {
    let policy = prodex_mojo_core::log::structured_log_field_policy(key, value)
        .expect("Mojo structured-log field policy returned invalid output");
    runtime_proxy_redact_log_field_value_with_policy(key, value, policy)
}

fn runtime_proxy_redact_log_field_value_with_policy(
    key: &str,
    value: &str,
    policy: prodex_mojo_core::log::StructuredLogFieldPolicy,
) -> String {
    let value = if !policy.known_safe && redaction_key_looks_sensitive(key) {
        "<redacted>".to_string()
    } else if policy.location {
        prodex_mojo_core::log::structured_log_strip_location(value)
            .expect("Mojo structured-log location policy returned invalid output")
    } else {
        value.to_string()
    };
    runtime_proxy_redact_log_text(&value)
}

pub fn runtime_proxy_log_event(message: &str) -> Option<&str> {
    LogTokens::new(message).first_word()
}

/// Returns the first standalone diagnostic token, accepting vertical-tab separators.
pub fn runtime_proxy_diagnostic_log_event(message: &str) -> Option<&str> {
    LogTokens::diagnostic(message).first_word()
}

/// Decodes and redacts diagnostic fields, accepting vertical-tab separators.
pub fn runtime_proxy_diagnostic_log_fields(message: &str) -> BTreeMap<String, String> {
    LogTokens::diagnostic(message)
        .filter_map(|token| match token {
            LogToken::Field { key, value } => Some((
                key.to_owned(),
                runtime_proxy_redact_log_field_value(
                    key,
                    &runtime_proxy_parse_log_field_value(value),
                ),
            )),
            LogToken::Word(_) => None,
        })
        .collect()
}

fn runtime_proxy_log_fields_to_map(
    fields: &[RuntimeProxyLogField<'_>],
) -> BTreeMap<String, String> {
    fields
        .iter()
        .map(|field| (field.key().to_string(), field.value().to_string()))
        .collect()
}

fn runtime_proxy_format_log_field_value_with_policy(
    key: &str,
    value: &str,
    policy: prodex_mojo_core::log::StructuredLogFieldPolicy,
) -> String {
    let value = if policy.free_form && !policy.stable_code {
        "<redacted>".to_string()
    } else {
        runtime_proxy_redact_log_field_value_with_policy(key, value, policy)
    };
    runtime_proxy_quote_log_field_value(&value)
}

fn runtime_proxy_quote_log_field_value(value: &str) -> String {
    let sanitized = prodex_mojo_core::log::structured_log_sanitize(value)
        .expect("Mojo structured-log sanitization returned invalid output");
    if sanitized.quote_required {
        serde_json::to_string(&sanitized.value).unwrap_or_else(|_| "\"\"".to_string())
    } else {
        sanitized.value
    }
}

fn runtime_proxy_sanitize_log_fragment(value: &str) -> String {
    prodex_mojo_core::log::structured_log_sanitize(value)
        .expect("Mojo structured-log sanitization returned invalid output")
        .value
}

fn runtime_proxy_parse_log_field_value(raw_value: &str) -> String {
    if raw_value.starts_with('"') {
        serde_json::from_str::<String>(raw_value)
            .unwrap_or_else(|_| raw_value.trim_matches('"').to_string())
    } else {
        raw_value.trim_matches('"').to_string()
    }
}

#[cfg(test)]
mod log_parser_tests {
    use super::*;

    #[test]
    fn renders_selected_fields_in_input_order_with_exact_spacing() {
        let fields = [
            runtime_proxy_log_field("clé", "one two"),
            runtime_proxy_log_field("", "omitted"),
            runtime_proxy_log_field("bad key", "omitted"),
            runtime_proxy_log_field("clé", "two"),
            runtime_proxy_log_field("empty", ""),
        ];
        assert_eq!(
            runtime_proxy_structured_log_message("", fields.clone()),
            "clé=\"one two\" clé=two empty=\"\""
        );
        assert_eq!(
            runtime_proxy_structured_log_message("évent ", fields),
            "évent  clé=\"one two\" clé=two empty=\"\""
        );
        assert_eq!(runtime_proxy_structured_log_message("", []), "");
        assert_eq!(runtime_proxy_structured_log_message(" ", []), " ");
    }

    #[test]
    #[should_panic(expected = "structured log message exceeds field or byte bounds")]
    fn structured_message_rejects_more_than_65536_selected_fields() {
        let fields = std::iter::repeat_n(runtime_proxy_log_field("field", "value"), 65_537);
        runtime_proxy_structured_log_message("", fields);
    }

    #[test]
    fn preserves_event_and_quoted_fields() {
        let parsed = runtime_proxy_parse_log_message(
            "  stream_read_error request=7 profile=\"alpha beta\" empty=\"\" note=\"bad \\\"quote\\\" \\\\ slash\" ",
        );
        assert_eq!(parsed.event(), Some("stream_read_error"));
        assert_eq!(
            parsed
                .fields()
                .iter()
                .map(|field| (field.key(), field.value()))
                .collect::<Vec<_>>(),
            vec![
                ("request", "7"),
                ("profile", "alpha beta"),
                ("empty", ""),
                ("note", "bad \"quote\" \\ slash"),
            ]
        );
    }

    #[test]
    fn handles_unicode_and_malformed_values() {
        let parsed =
            runtime_proxy_parse_log_message("évent clé=valeur another=\"é space\" key= tail");
        assert_eq!(parsed.event(), Some("évent"));
        assert_eq!(
            parsed
                .fields()
                .iter()
                .map(|field| (field.key(), field.value()))
                .collect::<Vec<_>>(),
            vec![("clé", "valeur"), ("another", "é space")]
        );
        assert_eq!(runtime_proxy_log_event("  event key=1"), Some("event"));
        assert_eq!(runtime_proxy_log_event("key=value"), None);
    }

    #[test]
    fn parses_the_first_word_after_fields_and_ignores_empty_assignments() {
        let message = "=skip pre=\"quoted \\\"value\\\"\"adjacent=result empty= first later repeated=1 repeated=2";
        let parsed = runtime_proxy_parse_log_message(message);
        assert_eq!(runtime_proxy_log_event(message), Some("first"));
        assert_eq!(parsed.event(), Some("first"));
        assert_eq!(
            parsed
                .fields()
                .iter()
                .map(|field| (field.key(), field.value()))
                .collect::<Vec<_>>(),
            vec![
                ("pre", "quoted \"value\""),
                ("adjacent", "result"),
                ("repeated", "1"),
                ("repeated", "2"),
            ]
        );
        assert_eq!(
            parsed.fields_map().get("repeated").map(String::as_str),
            Some("2")
        );
        assert_eq!(
            runtime_proxy_log_event("\u{b}event another"),
            Some("\u{b}event")
        );
    }

    #[test]
    fn parses_form_feed_log_separators_without_changing_quoted_values() {
        let message = "\u{c}event\u{c}first=one\u{c}second=\"two\u{c}part\"";
        let parsed = runtime_proxy_parse_log_message(message);

        assert_eq!(parsed.event(), Some("event"));
        assert_eq!(
            parsed
                .fields()
                .iter()
                .map(|field| (field.key(), field.value()))
                .collect::<Vec<_>>(),
            vec![("first", "one"), ("second", "two\u{c}part")]
        );
        assert_eq!(runtime_proxy_log_event(message), Some("event"));
    }
}
