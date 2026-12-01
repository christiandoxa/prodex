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
