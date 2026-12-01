use super::*;

fn test_session_report(id: &str) -> SessionReport {
    let mut report = SessionReport::from_path(Path::new(&format!("/tmp/{id}.jsonl")), 0);
    prodex_session_store::apply_session_json_line(
        &mut report,
        r#"{"timestamp":"2026-06-26T10:00:00Z","type":"session_meta","payload":{"thread_name":"Build UI","cwd":"/tmp/prodex"}}"#,
    );
    report.set_profile(Some("main".to_string()));
    report.set_model_provider(Some("openai".to_string()));
    report
}

#[test]
fn session_output_mode_preserves_formats_and_conflict_error() {
    assert_eq!(
        session_output_mode(false, false, false).unwrap(),
        SessionOutputPlan::Text
    );
    assert_eq!(
        session_output_mode(true, false, false).unwrap(),
        SessionOutputPlan::Json
    );
    assert_eq!(
        session_output_mode(false, true, false).unwrap(),
        SessionOutputPlan::IdOnly
    );
    assert_eq!(
        session_output_mode(false, false, true).unwrap(),
        SessionOutputPlan::ResumeCommand
    );
    for (json, id_only, resume_command) in [
        (true, true, false),
        (true, false, true),
        (false, true, true),
        (true, true, true),
    ] {
        assert_eq!(
            session_output_mode(json, id_only, resume_command)
                .unwrap_err()
                .to_string(),
            "--json, --id-only, and --resume-command cannot be combined"
        );
    }
}

#[test]
fn session_resume_repair_plan_keeps_repair_precedence() {
    assert_eq!(
        session_resume_repair_action(true, false, false).unwrap(),
        SessionResumeRepairAction::Continue
    );
    assert_eq!(
        session_resume_repair_action(true, true, true).unwrap(),
        SessionResumeRepairAction::Continue
    );
    assert_eq!(
        session_resume_repair_action(false, false, false).unwrap(),
        SessionResumeRepairAction::InspectUnrepairable
    );
    assert_eq!(
        session_resume_repair_action(false, true, true).unwrap(),
        SessionResumeRepairAction::Reject
    );
    assert_eq!(
        session_resume_repair_action(false, true, false).unwrap(),
        SessionResumeRepairAction::Continue
    );
}

#[test]
fn session_scroll_plan_keeps_key_and_viewport_boundaries() {
    let page_down = KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE);
    assert_eq!(
        session_scroll_update(Some(&page_down), 8, 4, 10).unwrap(),
        (10, false)
    );

    let page_up = KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE);
    assert_eq!(
        session_scroll_update(Some(&page_up), 2, 4, 10).unwrap(),
        (0, false)
    );

    let end = KeyEvent::new(KeyCode::End, KeyModifiers::NONE);
    assert_eq!(
        session_scroll_update(Some(&end), 2, 4, 10).unwrap(),
        (10, false)
    );

    let ctrl_z = KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert_eq!(
        session_scroll_update(Some(&ctrl_z), 10, 4, 10).unwrap(),
        (10, true)
    );

    let other = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
    assert_eq!(
        session_scroll_update(Some(&other), 5, 4, 10).unwrap(),
        (5, false)
    );
    let down_at_end = KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE);
    assert_eq!(
        session_scroll_update(Some(&down_at_end), 10, 4, 10).unwrap(),
        (10, false)
    );

    for (code, modifiers, expected) in [
        (KeyCode::Down, KeyModifiers::NONE, (5, false)),
        (KeyCode::Up, KeyModifiers::NONE, (3, false)),
        (KeyCode::Home, KeyModifiers::NONE, (0, false)),
        (KeyCode::Esc, KeyModifiers::NONE, (4, true)),
        (KeyCode::Enter, KeyModifiers::NONE, (4, true)),
        (KeyCode::Char('q'), KeyModifiers::NONE, (4, true)),
        (KeyCode::Char('c'), KeyModifiers::NONE, (4, false)),
        (KeyCode::Char('c'), KeyModifiers::CONTROL, (4, true)),
    ] {
        let key = KeyEvent::new(code, modifiers);
        assert_eq!(
            session_scroll_update(Some(&key), 4, 4, 10).unwrap(),
            expected
        );
    }
}

#[test]
fn session_scroll_update_rejects_invalid_scroll_bounds() {
    let down = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
    assert!(session_scroll_update(Some(&down), 3, 0, 3).is_err());
    assert!(session_scroll_update(Some(&down), 5, 2, 4).is_err());
}

#[test]
fn session_report_viewport_plan_scales_with_reports() {
    let empty = terminal_ui::session_report_viewport_plan(0, 24);
    assert!(empty.inline_height >= 1);
    let reports = [test_session_report("a"), test_session_report("b")];
    let plan = terminal_ui::session_report_viewport_plan(reports.len(), 24);
    assert!(usize::from(plan.inline_height) >= 8);
    assert_eq!(plan.total_lines, 8);
}

#[test]
fn session_report_tui_item_contains_key_fields() {
    let report = test_session_report("session-1");
    let item = session_report_tui_item(&report);
    let text = format!("{item:?}");
    assert!(text.contains("session-1"));
    assert!(text.contains("Build UI"));
    assert!(text.contains("main"));
    assert!(text.contains("openai"));
}
