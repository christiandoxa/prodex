use super::*;

#[test]
fn classifies_transport_failure_messages() {
    assert_eq!(
        runtime_transport_failure_kind_from_message("FAILED TO LOOKUP ADDRESS INFORMATION"),
        Some(RuntimeTransportFailureKind::Dns)
    );
    assert_eq!(
        runtime_transport_failure_kind_from_message("TLS handshake failed"),
        Some(RuntimeTransportFailureKind::TlsHandshake)
    );
    assert_eq!(
        runtime_transport_failure_kind_from_message("websocket handshake timed out"),
        Some(RuntimeTransportFailureKind::ConnectTimeout)
    );
    assert_eq!(
        runtime_transport_failure_kind_from_message("stream closed before response.completed"),
        Some(RuntimeTransportFailureKind::UpstreamClosedBeforeCommit)
    );
    assert_eq!(
        runtime_transport_failure_kind_from_message("connection closed before message completed"),
        Some(RuntimeTransportFailureKind::UpstreamClosedBeforeCommit)
    );
    assert_eq!(
        runtime_transport_failure_kind_from_message("TLS connection refused after DNS lookup"),
        Some(RuntimeTransportFailureKind::Dns)
    );
    assert_eq!(
        runtime_transport_failure_kind_from_message("unrelated failure"),
        None
    );
}

#[test]
fn rejects_oversized_transport_failure_messages() {
    const MESSAGE_LIMIT: usize = 262_144;
    let mut message = "DNS".to_owned();
    message.extend(std::iter::repeat_n('x', MESSAGE_LIMIT - message.len()));
    assert_eq!(
        runtime_transport_failure_kind_from_message(&message),
        Some(RuntimeTransportFailureKind::Dns)
    );
    message.push('x');
    assert_eq!(runtime_transport_failure_kind_from_message(&message), None);
}

#[test]
fn maps_io_errors_to_transport_kinds() {
    let err = io::Error::new(io::ErrorKind::ConnectionRefused, "refused");
    assert_eq!(
        runtime_transport_failure_kind_from_io_error(&err),
        Some(RuntimeTransportFailureKind::ConnectRefused)
    );
}

#[test]
fn maps_failure_kind_to_log_marker_and_penalty() {
    assert_eq!(
        runtime_upstream_connect_failure_marker(Some(RuntimeTransportFailureKind::Dns)),
        "upstream_connect_dns_error"
    );
    assert_eq!(
        runtime_profile_transport_health_penalty(RuntimeTransportFailureKind::Dns),
        RUNTIME_PROFILE_CONNECT_FAILURE_HEALTH_PENALTY
    );
    assert_eq!(
        runtime_profile_transport_health_penalty(RuntimeTransportFailureKind::BrokenPipe),
        RUNTIME_PROFILE_TRANSPORT_FAILURE_HEALTH_PENALTY
    );
    assert_eq!(
        runtime_transport_failure_kind_label(
            RuntimeTransportFailureKind::UpstreamClosedBeforeCommit
        ),
        "upstream_closed_before_commit"
    );
    assert_eq!(
        runtime_upstream_connect_failure_marker(Some(RuntimeTransportFailureKind::ReadTimeout)),
        "upstream_connect_timeout"
    );
    assert_eq!(
        runtime_upstream_connect_failure_marker(None),
        "upstream_connect_error"
    );
}
