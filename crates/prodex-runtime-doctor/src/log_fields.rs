use std::collections::BTreeMap;

pub use runtime_proxy_crate::runtime_proxy_log_fields;

const MAX_DIAGNOSTIC_REASONS: usize = 65_536;

pub(crate) fn runtime_doctor_log_message_has_marker(message: &str, marker: &str) -> bool {
    const PUNCTUATION: &[char] = &[
        '`', '\'', '"', '[', ']', '(', ')', '{', '}', ',', '.', ';', ':',
    ];
    message
        .split_whitespace()
        .any(|token| token.trim_matches(PUNCTUATION) == marker)
}

pub(crate) fn runtime_doctor_string_field(
    fields: &BTreeMap<String, String>,
    key: &str,
) -> Option<String> {
    fields
        .get(key)
        .filter(|value| !runtime_doctor_ignored_log_value(value))
        .cloned()
}

pub(crate) fn runtime_doctor_parse_usize_field(
    fields: &BTreeMap<String, String>,
    key: &str,
) -> Option<usize> {
    fields.get(key)?.parse().ok()
}

pub(crate) fn runtime_doctor_split_reason_field(
    fields: &BTreeMap<String, String>,
    key: &str,
) -> Vec<String> {
    let Some(value) = fields.get(key) else {
        return Vec::new();
    };
    value
        .split(',')
        .map(str::trim)
        .filter(|reason| !runtime_doctor_ignored_log_value(reason))
        .take(MAX_DIAGNOSTIC_REASONS)
        .map(str::to_owned)
        .collect()
}

pub(crate) fn runtime_doctor_ignored_log_value(value: &str) -> bool {
    matches!(value, "" | "-")
}

#[cfg(test)]
mod marker_boundary_tests {
    use super::{runtime_doctor_ignored_log_value, runtime_doctor_log_message_has_marker};

    #[test]
    fn absent_log_values_require_exact_empty_or_placeholder_text() {
        assert!(runtime_doctor_ignored_log_value(""));
        assert!(runtime_doctor_ignored_log_value("-"));
        assert!(!runtime_doctor_ignored_log_value(" - "));
        assert!(!runtime_doctor_ignored_log_value("value"));
    }

    #[test]
    fn matches_exact_unicode_whitespace_delimited_marker_after_punctuation() {
        for message in [
            "[2026-10-16] smart_context_autopilot request=1",
            "alpha\u{a0}(smart_context_autopilot);\u{3000}beta",
            "`\"smart_context_autopilot\"`",
            "smart_context_autopilot",
        ] {
            assert!(
                runtime_doctor_log_message_has_marker(message, "smart_context_autopilot"),
                "{message}"
            );
        }
        for message in [
            "smart_context_autopilot_extra",
            "prefixsmart_context_autopilot",
            "smart_context_autopilot=1",
            "alpha\u{a0}smart_context_autopilotz",
            "",
        ] {
            assert!(
                !runtime_doctor_log_message_has_marker(message, "smart_context_autopilot"),
                "{message}"
            );
        }
        assert!(runtime_doctor_log_message_has_marker("...", ""));
        assert!(!runtime_doctor_log_message_has_marker("", ""));
    }
}
