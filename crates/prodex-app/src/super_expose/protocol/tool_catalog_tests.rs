use super::*;

#[test]
fn tool_catalog_reports_order_event_limit_and_exec_annotations() {
    let optional_tools = ExposeOptionalTools::empty_for_tests();
    let catalog = tools(SuperExposeMode::Full, &optional_tools);
    assert_eq!(
        catalog
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "prodex_super_start",
            "prodex_super_status",
            "prodex_super_events",
            "prodex_super_result",
            "prodex_super_cancel",
            "prodex_super_list",
            "prodex_super_exec",
            "prodex_session_prompt_write",
            "prodex_session_preempt",
            "prodex_session_output_read",
        ]
    );
    assert_eq!(
        catalog[2]["inputSchema"]["properties"]["limit"]["maximum"],
        json!(MCP_MAX_EVENT_PAGE)
    );
    assert_eq!(
        catalog[6]["annotations"],
        json!({"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true})
    );
    assert_eq!(
        catalog[6]["_meta"],
        json!({"prodex/optionalTools": optional_tools.public_manifest()})
    );
    assert!(
        catalog[6]["description"]
            .as_str()
            .unwrap()
            .ends_with(" No validated Prodex optional-tool aliases are active for this endpoint.")
    );
}

#[test]
fn tool_catalog_exec_mode_reports_available_playwright_aliases() {
    let optional_tools = ExposeOptionalTools::with_tool_for_tests(
        prodex_optional_tools::OptionalToolId::PlaywrightMcp,
        Some(std::path::PathBuf::from("/synthetic/playwright")),
        std::path::PathBuf::from("/synthetic/prodex"),
    );
    let catalog = tools(SuperExposeMode::Exec, &optional_tools);
    assert_eq!(
        catalog,
        vec![tools(SuperExposeMode::Full, &optional_tools).remove(6)]
    );
    assert!(catalog[0]["description"].as_str().unwrap().ends_with(
        " Validated optional-tool aliases available at endpoint start: optional:playwright-mcp, optional:playwright. Prefer these aliases over guessing PATH locations."
    ));
}

#[test]
fn tool_arguments_and_session_identifiers_follow_the_public_contract() {
    assert!(
        validate_tool_arguments(
            "prodex_super_events",
            &json!({"run_id":"spr_", "after_seq":7})
        )
        .is_ok()
    );
    assert_eq!(
        validate_tool_arguments("prodex_super_events", &json!({"extra":true})),
        Err("unknown tool argument: extra".to_owned())
    );
    assert!(validate_tool_arguments("prodex_super_list", &json!({"run_id":"spr_"})).is_err());

    for id in ["spr_", "spr_ABC-123"] {
        assert_eq!(required_run_id(&json!({"run_id":id})).as_deref(), Ok(id));
    }
    assert!(required_run_id(&json!({"run_id":"spr_bad:1"})).is_err());
    assert_eq!(
        optional_bounded_string(&json!({"model":"model α"}), "model", 256)
            .unwrap()
            .as_deref(),
        Some("model α")
    );
    for invalid in [
        String::from("bad\nmodel"),
        String::from("bad\u{0085}model"),
        "x".repeat(257),
    ] {
        assert!(optional_bounded_string(&json!({"model":invalid}), "model", 256).is_err());
    }
}
