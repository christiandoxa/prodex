use super::*;

#[test]
fn precommit_hold_promotion_requires_fresh_promotable_websocket_request() {
    assert!(runtime_websocket_precommit_hold_promotion_allowed(
        false, None, None, None, None, true,
    ));
    assert!(!runtime_websocket_precommit_hold_promotion_allowed(
        true, None, None, None, None, true,
    ));
    assert!(!runtime_websocket_precommit_hold_promotion_allowed(
        false,
        Some("resp_1"),
        None,
        None,
        None,
        true,
    ));
    assert!(!runtime_websocket_precommit_hold_promotion_allowed(
        false,
        None,
        Some("session_1"),
        None,
        None,
        true,
    ));
    assert!(!runtime_websocket_precommit_hold_promotion_allowed(
        false,
        None,
        None,
        Some("turn_1"),
        None,
        true,
    ));
    assert!(!runtime_websocket_precommit_hold_promotion_allowed(
        false,
        None,
        None,
        None,
        Some("turn_1"),
        true,
    ));
    assert!(!runtime_websocket_precommit_hold_promotion_allowed(
        false, None, None, None, None, false,
    ));
}

#[test]
fn precommit_transport_retry_requires_replayable_fresh_request() {
    assert!(runtime_websocket_precommit_transport_retry_allowed(
        false, None, None, None, true,
    ));
    assert!(!runtime_websocket_precommit_transport_retry_allowed(
        true, None, None, None, true,
    ));
    assert!(!runtime_websocket_precommit_transport_retry_allowed(
        false,
        Some("resp_1"),
        None,
        None,
        true,
    ));
    assert!(!runtime_websocket_precommit_transport_retry_allowed(
        false,
        None,
        Some("turn_1"),
        None,
        true,
    ));
    assert!(!runtime_websocket_precommit_transport_retry_allowed(
        false,
        None,
        None,
        Some("turn_1"),
        true,
    ));
    assert!(!runtime_websocket_precommit_transport_retry_allowed(
        false, None, None, None, false,
    ));
}

#[test]
fn precommit_hold_promotion_event_does_not_commit_response_created() {
    let mut inspected = RuntimeInspectedWebsocketTextFrame {
        event_type: Some("response.created".to_string()),
        response_ids: vec!["resp_1".to_string()],
        ..RuntimeInspectedWebsocketTextFrame::default()
    };
    assert!(!runtime_websocket_precommit_hold_promotion_event_seen(
        &inspected
    ));

    inspected.response_ids.clear();
    assert!(!runtime_websocket_precommit_hold_promotion_event_seen(
        &inspected
    ));

    inspected.response_ids.push("resp_1".to_string());
    inspected.event_type = Some("response.in_progress".to_string());
    assert!(!runtime_websocket_precommit_hold_promotion_event_seen(
        &inspected
    ));
}

fn text_frame(event_type: Option<&str>) -> WebsocketResponseFrameInput<'_> {
    WebsocketResponseFrameInput {
        frame_kind: WebsocketResponseFrameKind::Text,
        event_type,
        text_nonempty: true,
        committed: false,
        precommit_hold: false,
        promoted_precommit_hold: false,
        retry_kind: None,
        terminal_hint: false,
        realtime_websocket: false,
        generation_started: false,
    }
}

#[test]
fn frame_sequence_preserves_prelude_buffering_and_binary_commit() {
    let mut committed = false;
    let generation_frame = text_frame(Some("response.output_text.delta"));
    let hold_frame = WebsocketResponseFrameInput {
        precommit_hold: true,
        ..text_frame(Some("response.created"))
    };
    for (input, action, commit, forward, generation_start, terminal) in [
        (
            WebsocketResponseFrameInput {
                frame_kind: WebsocketResponseFrameKind::Keepalive,
                ..generation_frame
            },
            WebsocketResponseFrameAction::Keepalive,
            false,
            false,
            false,
            false,
        ),
        (
            text_frame(None),
            WebsocketResponseFrameAction::ForwardUncommitted,
            false,
            true,
            false,
            false,
        ),
        (
            hold_frame,
            WebsocketResponseFrameAction::Buffer,
            false,
            false,
            false,
            false,
        ),
        (
            WebsocketResponseFrameInput {
                promoted_precommit_hold: true,
                ..hold_frame
            },
            WebsocketResponseFrameAction::CommitBuffered,
            true,
            false,
            false,
            false,
        ),
        (
            generation_frame,
            WebsocketResponseFrameAction::Forward,
            false,
            true,
            true,
            false,
        ),
        (
            text_frame(Some("response.completed")),
            WebsocketResponseFrameAction::Forward,
            false,
            true,
            false,
            true,
        ),
    ] {
        let plan =
            websocket_response_frame_plan(WebsocketResponseFrameInput { committed, ..input });
        assert_eq!(
            (
                plan.action,
                plan.commit,
                plan.forward,
                plan.generation_start,
                plan.terminal
            ),
            (action, commit, forward, generation_start, terminal)
        );
        committed |= plan.commit;
    }

    let binary = websocket_response_frame_plan(WebsocketResponseFrameInput {
        frame_kind: WebsocketResponseFrameKind::Binary,
        ..generation_frame
    });
    assert!(binary.commit && binary.forward);
    assert!(!binary.generation_start && !binary.record_response_ids);
}

#[test]
fn retry_takes_precedence_over_uncommitted_hold_and_terminal_hints() {
    for kind in [
        RuntimeWebsocketRetryInspectionKind::ConnectionLimitReached,
        RuntimeWebsocketRetryInspectionKind::QuotaBlocked,
        RuntimeWebsocketRetryInspectionKind::RateLimited,
        RuntimeWebsocketRetryInspectionKind::Overloaded,
        RuntimeWebsocketRetryInspectionKind::PreviousResponseNotFound,
    ] {
        let input = WebsocketResponseFrameInput {
            precommit_hold: true,
            promoted_precommit_hold: true,
            retry_kind: Some(kind),
            terminal_hint: true,
            ..text_frame(Some("response.failed"))
        };
        let plan = websocket_response_frame_plan(input);
        assert_eq!(plan.action, WebsocketResponseFrameAction::Retry(kind));
        assert!(!plan.commit && !plan.forward && !plan.terminal);

        let committed = websocket_response_frame_plan(WebsocketResponseFrameInput {
            committed: true,
            precommit_hold: false,
            ..input
        });
        assert_eq!(committed.action, WebsocketResponseFrameAction::Forward);
        assert!(committed.forward && committed.terminal && committed.record_response_ids);
        assert_eq!(
            committed.committed_previous_response_not_found,
            kind == RuntimeWebsocketRetryInspectionKind::PreviousResponseNotFound,
        );
    }
}

#[test]
fn matching_terminal_events_reset_only_the_eligible_upstream_socket() {
    for (event, terminal_hint, realtime_websocket, terminal, reset) in [
        ("response.completed", false, false, true, false),
        ("response.incomplete", false, false, true, true),
        ("response.incomplete", false, true, true, false),
        ("response.failed", false, false, true, true),
        ("error", false, false, false, false),
        ("error", true, false, true, true),
        ("error", true, true, true, false),
        ("response.output_text.done", false, false, false, false),
    ] {
        let plan = websocket_response_frame_plan(WebsocketResponseFrameInput {
            committed: true,
            terminal_hint,
            realtime_websocket,
            ..text_frame(Some(event))
        });
        assert_eq!(
            (plan.terminal, plan.reset_upstream_socket),
            (terminal, reset),
            "{event}"
        );
    }
}

#[test]
fn precommit_hold_preserves_inclusive_budget_and_saturated_counters() {
    let input = WebsocketPrecommitHoldInput {
        hold_count: u64::MAX,
        hold_bytes: u64::MAX - 4,
        frame_bytes: 10,
        promotion_allowed: false,
        promotion_event_seen: false,
        hold_promotion_event_seen: true,
        hard_affinity_limit: u64::MAX - 1,
        lookahead_budget: u64::MAX,
    };
    for (input, action) in [
        (input, WebsocketPrecommitHoldAction::RejectLimit),
        (
            WebsocketPrecommitHoldInput {
                hard_affinity_limit: u64::MAX,
                ..input
            },
            WebsocketPrecommitHoldAction::PromoteEvent,
        ),
        (
            WebsocketPrecommitHoldInput {
                promotion_event_seen: true,
                ..input
            },
            WebsocketPrecommitHoldAction::PromoteEvent,
        ),
        (
            WebsocketPrecommitHoldInput {
                promotion_allowed: true,
                ..input
            },
            WebsocketPrecommitHoldAction::PromoteLookahead,
        ),
    ] {
        assert_eq!(
            precommit_hold_state_plan(input),
            WebsocketPrecommitHoldPlan {
                hold_count: u64::MAX,
                hold_bytes: u64::MAX,
                promotion_event_seen: true,
                action,
            }
        );
    }
}

#[test]
fn transport_heartbeat_yields_to_the_existing_upstream_deadline() {
    for (elapsed, timeout, heartbeat_elapsed, expected) in [
        (0, 8000, 0, (false, false, 1000)),
        (1000, 8000, 1000, (false, true, 1000)),
        (7900, 8000, 0, (false, false, 100)),
        (7999, 8000, 1000, (false, true, 1)),
        (8000, 8000, 1000, (true, false, 0)),
        (100, 300000, 999, (false, false, 1)),
        (u64::MAX, u64::MAX, 0, (true, false, 0)),
        (0, u64::MAX, u64::MAX, (false, true, 1000)),
    ] {
        let plan = response_wait_plan(elapsed, timeout, heartbeat_elapsed).unwrap();
        assert_eq!((plan.expired, plan.heartbeat, plan.wait_ms), expected);
    }
    assert_eq!(response_wait_plan(0, 0, 1000), None);
}
