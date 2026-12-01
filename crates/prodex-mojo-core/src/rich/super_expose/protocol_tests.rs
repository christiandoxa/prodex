use super::*;

#[test]
fn dispatch_validation_preserves_request_id_and_param_precedence() {
    use SuperExposeDispatchDecision::*;

    assert_eq!(
        super_expose_dispatch_validation(
            "notifications/initialized",
            false,
            false,
            false,
            false,
            false,
            0,
        )
        .unwrap(),
        NotificationAccepted
    );
    assert_eq!(
        super_expose_dispatch_validation("ping", false, false, false, false, false, 0).unwrap(),
        NotificationUnsupported
    );
    assert_eq!(
        super_expose_dispatch_validation("ping", true, false, false, false, false, 0).unwrap(),
        InvalidRequestId
    );
    assert_eq!(
        super_expose_dispatch_validation("initialize", true, true, false, false, false, 0).unwrap(),
        InitializeParamsRequired
    );
    assert_eq!(
        super_expose_dispatch_validation("initialize", true, true, true, false, false, 0).unwrap(),
        ProtocolVersionRequired
    );
    assert_eq!(
        super_expose_dispatch_validation("tools/call", true, true, false, false, false, 0).unwrap(),
        ToolParamsRequired
    );
    assert_eq!(
        super_expose_dispatch_validation("tools/call", true, true, true, false, false, 0).unwrap(),
        ToolNameRequired
    );
    assert_eq!(
        super_expose_dispatch_validation("tools/call", true, true, true, false, true, 2).unwrap(),
        ToolArgumentsObjectRequired
    );
    assert_eq!(
        super_expose_dispatch_validation("tools/call", true, true, true, false, true, 0).unwrap(),
        Ok
    );
    assert_eq!(
        super_expose_dispatch_validation("unknown/method", true, true, false, false, false, 0)
            .unwrap(),
        Ok
    );
}

#[test]
fn route_labels_are_mojo_owned_and_canonical() {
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
        assert_eq!(route.method.label().unwrap(), expected_label);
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
        assert_eq!(route.tool.label().unwrap(), expected_label);
    }
}

#[test]
fn protocol_version_and_metadata_policy_preserve_precedence() {
    assert!(super_expose_protocol_version_supported("2026-07-28").unwrap());
    assert!(super_expose_protocol_version_supported("2024-11-05").unwrap());
    assert!(!super_expose_protocol_version_supported(&"x".repeat(512)).unwrap());

    assert_eq!(
        super_expose_protocol_metadata(
            "ping",
            Some("2025-11-25"),
            Some("2025-11-25"),
            None,
            None,
            None,
        )
        .unwrap(),
        SuperExposeProtocolDecision::Ok,
    );
    assert_eq!(
        super_expose_protocol_metadata(
            "ping",
            Some("2099-01-01"),
            Some("2026-07-28"),
            Some("ping"),
            None,
            None,
        )
        .unwrap(),
        SuperExposeProtocolDecision::UnsupportedVersion,
    );
    assert_eq!(
        super_expose_protocol_metadata(
            "ping",
            Some("2025-11-25"),
            Some("2026-07-28"),
            Some("ping"),
            None,
            None,
        )
        .unwrap(),
        SuperExposeProtocolDecision::VersionMismatch,
    );
    assert_eq!(
        super_expose_protocol_metadata("ping", Some("2026-07-28"), None, Some("ping"), None, None,)
            .unwrap(),
        SuperExposeProtocolDecision::MetadataRequired,
    );
    assert_eq!(
        super_expose_protocol_metadata(
            "ping",
            Some("2026-07-28"),
            Some("2026-07-28"),
            Some("tools/list"),
            None,
            None,
        )
        .unwrap(),
        SuperExposeProtocolDecision::MethodMismatch,
    );
    assert_eq!(
        super_expose_protocol_metadata(
            "tools/call",
            Some("2026-07-28"),
            Some("2026-07-28"),
            Some("tools/call"),
            Some("prodex_super_status"),
            Some("prodex_super_result"),
        )
        .unwrap(),
        SuperExposeProtocolDecision::NameMismatch,
    );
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
