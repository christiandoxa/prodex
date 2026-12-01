use super::*;
use std::collections::BTreeMap;

#[test]
fn structured_log_render_preserves_duplicates_and_separate_raw_field_map() {
    let event = RuntimeProxyLogEvent::new(
        "",
        [
            runtime_proxy_log_field("", "absent"),
            runtime_proxy_log_field("bad key", "absent"),
            runtime_proxy_log_field("a=b", "absent"),
            runtime_proxy_log_field("a\u{85}b", "absent"),
            runtime_proxy_log_field("clé", "one"),
            runtime_proxy_log_field("clé", "two"),
            runtime_proxy_log_field("empty", ""),
        ],
    );
    assert_eq!(event.render_message(), "clé=one clé=two empty=\"\"");
    assert_eq!(
        event.fields_map(),
        BTreeMap::from([
            ("".to_string(), "absent".to_string()),
            ("bad key".to_string(), "absent".to_string()),
            ("a=b".to_string(), "absent".to_string()),
            ("a\u{85}b".to_string(), "absent".to_string()),
            ("clé".to_string(), "two".to_string()),
            ("empty".to_string(), "".to_string()),
        ])
    );
}

#[test]
fn structured_log_render_preserves_empty_event_and_exact_separator_spacing() {
    for (event, fields, expected) in [
        ("", vec![], ""),
        ("", vec![runtime_proxy_log_field("bad\nkey", "hidden")], ""),
        ("\n", vec![], " "),
        (
            " ",
            vec![runtime_proxy_log_field("key", "value")],
            "  key=value",
        ),
        (
            "évent ",
            vec![runtime_proxy_log_field("key", "value")],
            "évent  key=value",
        ),
    ] {
        assert_eq!(
            runtime_proxy_structured_log_message(event, fields),
            expected
        );
    }
}

#[test]
fn structured_log_render_keeps_host_redaction_and_quoting_before_composition() {
    assert_eq!(
        runtime_proxy_structured_log_message(
            "event",
            [
                runtime_proxy_log_field("detail", "upstream_timeout"),
                runtime_proxy_log_field("detail", "arbitrary prose"),
                runtime_proxy_log_field("access_token", "fixture-secret-sentinel"),
                runtime_proxy_log_field("note", "line\nbreak"),
                runtime_proxy_log_field("note", "a\u{a0}b"),
                runtime_proxy_log_field("note", "\"quoted\"\\"),
            ],
        ),
        "event detail=upstream_timeout detail=<redacted> access_token=<redacted> note=\"line break\" note=a\u{a0}b note=\"\\\"quoted\\\"\\\\\""
    );
}

#[test]
fn structured_log_policy_preserves_code_bounds_and_location_masking() {
    let code = "a".repeat(128);
    assert_eq!(
        runtime_proxy_structured_log_message(
            "diagnostic\u{85}event",
            [
                runtime_proxy_log_field("profile_hash", "sample"),
                runtime_proxy_log_field("ERROR", code.as_str()),
                runtime_proxy_log_field("ERROR", format!("{code}a")),
                runtime_proxy_log_field("ERROR", "not-a-code-sk_fixture"),
                runtime_proxy_log_field("PATH", "/v1/responses#fragment?query"),
                runtime_proxy_log_field(
                    "upstream_url",
                    "https://local:fixture@relay@example.com/é?fixture-token",
                ),
                runtime_proxy_log_field("note", "first\u{7f}second\u{85}third"),
            ],
        ),
        format!(
            "diagnostic event profile_hash=sample ERROR={code} ERROR=<redacted> ERROR=<redacted> PATH=/v1/responses upstream_url=https://<redacted>@example.com/é note=\"first second third\""
        )
    );
}
