use super::*;

#[test]
fn route_labels_are_canonical() {
    for (method, expected_kind, expected_label) in [
        (
            "server/discover",
            SuperExposeMethod::ServerDiscover,
            "server_discover",
        ),
        ("initialize", SuperExposeMethod::Initialize, "initialize"),
        ("ping", SuperExposeMethod::Ping, "ping"),
        ("tools/list", SuperExposeMethod::ToolsList, "tools_list"),
        ("tools/call", SuperExposeMethod::ToolsCall, "tools_call"),
        (
            "notifications/initialized",
            SuperExposeMethod::Notification,
            "notification",
        ),
        ("unknown/method", SuperExposeMethod::Unknown, "unknown"),
    ] {
        let route = super_expose_route(method, None).unwrap();
        assert_eq!(route.method, expected_kind);
        assert_eq!(route.method.label(), expected_label);
    }
    for (tool, expected_kind, expected_label) in [
        ("prodex_super_start", SuperExposeTool::Start, "start"),
        ("prodex_super_status", SuperExposeTool::Status, "status"),
        ("prodex_super_events", SuperExposeTool::Events, "events"),
        ("prodex_super_result", SuperExposeTool::Result, "result"),
        ("prodex_super_cancel", SuperExposeTool::Cancel, "cancel"),
        ("prodex_super_list", SuperExposeTool::List, "list"),
        ("prodex_super_exec", SuperExposeTool::Exec, "exec"),
        (
            "prodex_session_prompt_write",
            SuperExposeTool::SessionPromptWrite,
            "session_prompt_write",
        ),
        (
            "prodex_session_preempt",
            SuperExposeTool::SessionPreempt,
            "session_preempt",
        ),
        (
            "prodex_session_output_read",
            SuperExposeTool::SessionOutputRead,
            "session_output_read",
        ),
        ("unknown", SuperExposeTool::Unknown, "unknown"),
    ] {
        let route = super_expose_route("tools/call", Some(tool)).unwrap();
        assert_eq!(route.tool, expected_kind);
        assert_eq!(route.tool.label(), expected_label);
    }
}

#[test]
fn media_headers_and_json_nesting_match_rust_contract() {
    assert!(
        super_expose_content_type_allowed(Some("\u{2003}APPLICATION/JSON\u{3000}; charset=utf-8"))
            .unwrap()
    );
    assert!(!super_expose_content_type_allowed(None).unwrap());
    assert!(
        super_expose_accept_allowed(Some("text/plain;q=0.2, \u{2003}application/json ; q=1"))
            .unwrap()
    );
    assert!(!super_expose_accept_allowed(Some("text/plain")).unwrap());

    let body = br#"{"text":"[{}]","items":[{}]}"#;
    assert!(super_expose_json_nesting_within_limit(body, 3).unwrap());
    assert!(!super_expose_json_nesting_within_limit(body, 2).unwrap());
    assert!(!super_expose_json_nesting_within_limit(b"}", 64).unwrap());
    assert!(!super_expose_json_nesting_within_limit(b"{\"x\":\"abc\\", 64).unwrap());
}
