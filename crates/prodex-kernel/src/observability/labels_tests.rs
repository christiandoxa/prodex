use super::*;

#[test]
fn log_labels_keep_catalog_aliases_case_and_unicode_fallbacks() {
    for (source, expected) in [
        ("request", "REQUEST"),
        ("mcp", "MCP"),
        ("agent", "AGENT"),
        ("load", "LOAD"),
        ("event", "EVENT"),
        ("ws", "WEBSOCKET"),
        ("turn-context", "MODEL"),
        ("session-context", "SESSION"),
        ("prompt-engineering", "PROMPT"),
        ("tool-output", "TOOL RESULT"),
        ("tool-call:", "TOOL CALL"),
        ("tool-call:é", "TOOL CALL"),
        ("tokens", "TOKENS"),
        ("hook", "HOOK"),
        ("user", "USER"),
        ("assistant", "ASSISTANT"),
        ("reasoning", "REASONING"),
        ("", "stream "),
        ("REQUEST", "stream REQUEST"),
        ("tool-call", "stream tool-call"),
        ("未知", "stream 未知"),
        ("a\u{85}b", "stream a\u{85}b"),
    ] {
        assert_eq!(render_log_event_label(source), Ok(expected.into()));
    }
    let long = "é".repeat(20_000);
    assert_eq!(render_log_event_label(&long), Ok(format!("stream {long}")));
}
