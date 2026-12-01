use super::{
    RUNTIME_PROXY_REQUEST_CAPTURE_FAILED_MESSAGE, RUNTIME_PROXY_REQUEST_REWRITE_FAILED_MESSAGE,
    capture_runtime_proxy_request_with_memory, runtime_proxy_capture_memory_response,
    runtime_proxy_content_length_value, runtime_proxy_dispatch_error_log_value,
    runtime_proxy_error_is_body_too_large, runtime_proxy_max_request_body_bytes,
};
use std::io::{Read, Write};

#[test]
fn captured_body_memory_is_bounded_and_released() {
    let budget = crate::runtime_request_memory::RequestMemoryBudget::new(32);
    let server = tiny_http::Server::http("127.0.0.1:0").expect("server");
    let address = server.server_addr().to_ip().expect("address");
    for (framing, body) in [
        ("Content-Length: 5\r\n", "abcde"),
        (
            "Transfer-Encoding: chunked\r\n",
            "3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n",
        ),
    ] {
        let mut client = std::net::TcpStream::connect(address).expect("connect");
        write!(client, "POST /responses HTTP/1.1\r\nHost: localhost\r\n{framing}Connection: close\r\n\r\n{body}")
            .expect("send");
        let mut request = server.recv().expect("request");
        let result =
            capture_runtime_proxy_request_with_memory(&mut request, u64::MAX, budget.guard());
        let error = result.err().expect("memory exhaustion");
        request
            .respond(runtime_proxy_capture_memory_response(&error).expect("resource response"))
            .expect("respond");
        let mut response = String::new();
        client.read_to_string(&mut response).expect("read response");
        assert!(response.starts_with("HTTP/1.1 503"), "{response}");
        assert!(
            response.contains("\"code\":\"service_unavailable\""),
            "{response}"
        );
        assert!(!response.contains("abcde"));
        assert!(
            budget.guard().reserve_body_bytes(4).is_ok(),
            "failed capture must release its reservation"
        );
    }

    let mut client = std::net::TcpStream::connect(address).expect("connect");
    write!(client, "POST /responses HTTP/1.1\r\nHost: localhost\r\nContent-Length: 4\r\nConnection: close\r\n\r\nabcd").expect("send");
    let mut request = server.recv().expect("request");
    let first = capture_runtime_proxy_request_with_memory(&mut request, u64::MAX, budget.guard())
        .expect("body fits exactly");
    assert_eq!(first.request.body, b"abcd");
    request
        .respond(tiny_http::Response::empty(200))
        .expect("respond");

    let mut client = std::net::TcpStream::connect(address).expect("connect");
    write!(client, "POST /responses HTTP/1.1\r\nHost: localhost\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx").expect("send");
    let mut request = server.recv().expect("request");
    let error = capture_runtime_proxy_request_with_memory(&mut request, u64::MAX, budget.guard())
        .err()
        .expect("concurrent capture is bounded");
    request
        .respond(runtime_proxy_capture_memory_response(&error).expect("resource response"))
        .expect("respond");
    drop(first);
    assert!(
        budget.guard().reserve_body_bytes(4).is_ok(),
        "completed capture must release its reservation"
    );
}

#[test]
fn capture_applies_the_same_limit_to_declared_and_chunked_bodies() {
    let budget = crate::runtime_request_memory::RequestMemoryBudget::new(1024);
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = server.server_addr().to_ip().unwrap();
    for (framing, body) in [
        ("Content-Length: 5\r\n", "abcde"),
        ("Transfer-Encoding: chunked\r\n", "5\r\nabcde\r\n0\r\n\r\n"),
    ] {
        for limit in [4, 5] {
            let mut client = std::net::TcpStream::connect(address).unwrap();
            write!(client, "POST /responses HTTP/1.1\r\nHost: localhost\r\n{framing}Connection: close\r\n\r\n{body}").unwrap();
            let mut request = server.recv().unwrap();
            match capture_runtime_proxy_request_with_memory(&mut request, limit, budget.guard()) {
                Ok(captured) => {
                    assert_eq!(limit, 5);
                    assert_eq!(captured.request.body, b"abcde");
                }
                Err(error) => {
                    assert_eq!(limit, 4);
                    assert!(runtime_proxy_error_is_body_too_large(&error));
                }
            }
            request.respond(tiny_http::Response::empty(200)).unwrap();
        }
    }
}

#[test]
fn runtime_proxy_max_request_body_bytes_rejects_invalid_env_values() {
    for (value, message) in [
        (
            "",
            "PRODEX_RUNTIME_PROXY_MAX_REQUEST_BODY_BYTES cannot be empty",
        ),
        (
            " 64 ",
            "PRODEX_RUNTIME_PROXY_MAX_REQUEST_BODY_BYTES must not contain whitespace",
        ),
        (
            "not-a-number",
            "PRODEX_RUNTIME_PROXY_MAX_REQUEST_BODY_BYTES must be an unsigned integer",
        ),
        (
            "0",
            "PRODEX_RUNTIME_PROXY_MAX_REQUEST_BODY_BYTES must be greater than zero",
        ),
    ] {
        let _guard = crate::test_support::TestEnvVarGuard::set(
            "PRODEX_RUNTIME_PROXY_MAX_REQUEST_BODY_BYTES",
            value,
        );

        let err = runtime_proxy_max_request_body_bytes().unwrap_err();

        assert!(err.to_string().contains(message));
    }
}

#[test]
fn runtime_proxy_dispatch_consumer_preserves_empty_malformed_and_exact_headers() {
    for value in ["", "  ", "malformed", "18446744073709551616"] {
        assert_eq!(runtime_proxy_content_length_value(value).unwrap(), None);
    }
    assert_eq!(
        runtime_proxy_content_length_value(" +64 ").unwrap(),
        Some(64)
    );
    assert_eq!(
        runtime_proxy_content_length_value(" \u{2003}64\u{2003} ").unwrap(),
        Some(64)
    );
    assert_eq!(
        runtime_proxy_content_length_value("18446744073709551615").unwrap(),
        Some(u64::MAX)
    );
}

#[test]
fn runtime_proxy_max_request_body_bytes_accepts_exact_env_value() {
    let _guard = crate::test_support::TestEnvVarGuard::set(
        "PRODEX_RUNTIME_PROXY_MAX_REQUEST_BODY_BYTES",
        "64",
    );

    assert_eq!(runtime_proxy_max_request_body_bytes().unwrap(), 64);
}

#[test]
fn dispatch_local_error_messages_are_stable_and_redacted() {
    for message in [
        RUNTIME_PROXY_REQUEST_CAPTURE_FAILED_MESSAGE,
        RUNTIME_PROXY_REQUEST_REWRITE_FAILED_MESSAGE,
    ] {
        assert!(!message.contains("token"));
        assert!(!message.contains("Authorization"));
        assert!(!message.contains("127.0.0.1"));
        assert!(!message.contains("serde"));
        assert!(!message.contains("json"));
        assert!(!message.contains("reqwest"));
    }
    assert_eq!(
        RUNTIME_PROXY_REQUEST_CAPTURE_FAILED_MESSAGE,
        "proxied request could not be captured"
    );
    assert_eq!(
        RUNTIME_PROXY_REQUEST_REWRITE_FAILED_MESSAGE,
        "proxied request could not be prepared"
    );
}

#[test]
fn dispatch_error_log_value_redacts_secret_like_material() {
    let message = runtime_proxy_dispatch_error_log_value(
        "proxy failed: Authorization: Bearer dispatch-token and api_key=dispatch-key",
    );

    assert!(message.contains("Authorization: Bearer <redacted>"));
    assert!(message.contains("api_key=<redacted>"));
    assert!(!message.contains("dispatch-token"));
    assert!(!message.contains("dispatch-key"));
}
