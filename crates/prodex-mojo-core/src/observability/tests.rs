use super::*;
#[test]
fn websocket_executor_labels_are_mojo_owned() {
    assert_eq!(
        runtime_websocket_local_pressure_label(0).unwrap(),
        "dns_resolve_timeout"
    );
    assert_eq!(
        runtime_websocket_local_pressure_label(2).unwrap(),
        "tcp_connect_executor_overflow"
    );
    assert_eq!(runtime_websocket_task_label(0).unwrap(), "tcp_connect");
    assert_eq!(
        runtime_websocket_worker_thread_prefix(1).unwrap(),
        "prodex-ws-dns"
    );
    assert_eq!(
        runtime_websocket_dispatcher_thread_name(0).unwrap(),
        "prodex-ws-connect-dispatch"
    );
    assert_eq!(
        runtime_websocket_overflow_enqueue_event(1).unwrap(),
        "websocket_dns_overflow_enqueue"
    );
    assert_eq!(
        runtime_websocket_overflow_dispatch_event(0).unwrap(),
        "websocket_connect_overflow_dispatch"
    );
    assert_eq!(
        runtime_websocket_overflow_reject_event(1).unwrap(),
        "websocket_dns_overflow_reject"
    );
    assert_eq!(
        runtime_websocket_task_label(2),
        Err(MojoError::InvalidInput)
    );
}

#[test]
fn runtime_proxy_observability_labels_are_mojo_owned() {
    assert_eq!(
        runtime_websocket_direct_fallback_reason_label(0).unwrap(),
        "precommit_budget_exhausted"
    );
    assert_eq!(runtime_http_error_class_label(4).unwrap(), "transient_5xx");
    assert_eq!(
        runtime_http_error_action_label(1).unwrap(),
        "rotate_profile"
    );
    assert_eq!(
        runtime_precommit_quota_block_reason_label(2).unwrap(),
        "quota_windows_unavailable_after_reprobe"
    );
    assert_eq!(
        runtime_quota_pressure_band_reason_label(3).unwrap(),
        "quota_exhausted"
    );
    assert_eq!(
        runtime_quota_window_status_reason_label(2).unwrap(),
        "critical"
    );
    assert_eq!(runtime_quota_source_label(1).unwrap(), "persisted_snapshot");
    assert_eq!(
        runtime_http_error_class_label(6),
        Err(MojoError::InvalidInput)
    );
    assert_eq!(runtime_quota_source_label(2), Err(MojoError::InvalidInput));
}

#[test]
fn operational_event_source_labels_cover_every_source() {
    assert_eq!(operational_event_source_label(0).unwrap(), None);
    assert_eq!(
        (1..=19)
            .map(|kind| operational_event_source_label(kind).unwrap().unwrap())
            .collect::<Vec<_>>(),
        [
            "request", "mcp", "agent", "route", "quota", "retry", "backoff", "health", "error",
            "model", "upstream", "stream", "response", "terminal", "tool", "load", "smart",
            "compact", "event"
        ]
    );
    assert_eq!(
        operational_event_source_label(20),
        Err(MojoError::InvalidInput)
    );
}

#[test]
fn operational_detail_plans_keep_order_and_the_stream_elapsed_label() {
    let general = operational_event_detail_plan("event", false).unwrap();
    let keys = general.iter().map(|detail| detail.key).collect::<Vec<_>>();
    assert_eq!(&keys[..3], ["profile", "route", "provider"]);
    assert_eq!(
        general
            .iter()
            .find(|detail| detail.key == "path")
            .unwrap()
            .format,
        OperationalDetailFormat::Endpoint
    );
    let quota = operational_event_detail_plan("quota", false).unwrap();
    assert_eq!(
        (quota[3].key, quota[3].label, quota[3].format),
        (
            "five_hour_remaining",
            "5h",
            OperationalDetailFormat::Percent
        )
    );
    let stream = operational_event_detail_plan("stream", false).unwrap();
    let first_chunk = operational_event_detail_plan("stream", true).unwrap();
    assert_eq!(
        (stream[3].key, stream[3].label),
        ("elapsed_ms", "latency_ms")
    );
    assert_eq!(
        (first_chunk[3].key, first_chunk[3].label),
        ("elapsed_ms", "ttft_ms")
    );
    assert_eq!(
        operational_event_detail_plan("", false),
        Err(MojoError::InvalidInput)
    );
}
