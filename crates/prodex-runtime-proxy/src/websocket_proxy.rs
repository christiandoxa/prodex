use base64::Engine;
use std::collections::VecDeque;
use std::io::{self, Read};
use std::net::SocketAddr;

const MAX_PROXY_TEXT_BYTES: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeWebsocketTarget {
    pub host: String,
    pub port: u16,
    pub authority: String,
}

pub fn runtime_interleave_socket_addrs(addrs: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let (mut primary, mut secondary): (VecDeque<_>, VecDeque<_>) =
        addrs.into_iter().partition(|addr| addr.is_ipv6());
    let prefer_ipv6 = primary.front().is_some();
    if !prefer_ipv6 {
        std::mem::swap(&mut primary, &mut secondary);
    }

    let mut ordered = Vec::with_capacity(primary.len().saturating_add(secondary.len()));
    loop {
        let mut progressed = false;
        if let Some(addr) = primary.pop_front() {
            ordered.push(addr);
            progressed = true;
        }
        if let Some(addr) = secondary.pop_front() {
            ordered.push(addr);
            progressed = true;
        }
        if !progressed {
            break;
        }
    }
    ordered
}

pub fn runtime_websocket_target_from_parts(
    host: &str,
    port: Option<u16>,
    scheme: Option<&str>,
) -> RuntimeWebsocketTarget {
    let host = runtime_websocket_normalize_host(host);
    let port = port.unwrap_or_else(|| {
        let scheme = scheme.unwrap_or_default();
        assert!(
            scheme.len() <= 64,
            "websocket proxy scheme exceeds 64 bytes"
        );
        if matches!(scheme, "wss" | "https") {
            443
        } else {
            80
        }
    });
    let authority = runtime_websocket_authority(&host, port);
    RuntimeWebsocketTarget {
        host,
        port,
        authority,
    }
}

pub fn runtime_websocket_proxy_url_candidate(value: &str) -> Option<String> {
    check_proxy_text_bound(value);
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else if trimmed.contains("://") {
        Some(trimmed.to_owned())
    } else {
        Some(format!("http://{trimmed}"))
    }
}

pub fn runtime_websocket_no_proxy_value_matches(value: &str, host: &str, port: u16) -> bool {
    check_proxy_text_bound(value);
    check_proxy_text_bound(host);
    let host = trim_host_brackets(host);
    value
        .split(',')
        .any(|pattern| no_proxy_pattern_matches(pattern, host, port))
}

pub fn runtime_websocket_http_connect_request(
    authority: &str,
    proxy_authorization: Option<&str>,
) -> String {
    let mut request = format!(
        "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\nProxy-Connection: Keep-Alive\r\n",
    );
    if let Some(header) = proxy_authorization {
        request.push_str("Proxy-Authorization: ");
        request.push_str(header);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    request
}

pub fn runtime_websocket_proxy_authorization_header(
    username: &str,
    password: Option<&str>,
) -> Option<String> {
    if username.is_empty() {
        return None;
    }
    // URL userinfo is percent-encoded; the proxy authenticates the decoded bytes.
    let mut credentials = percent_encoding::percent_decode_str(username).collect::<Vec<_>>();
    credentials.push(b':');
    credentials.extend(percent_encoding::percent_decode_str(
        password.unwrap_or_default(),
    ));
    Some(format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(credentials)
    ))
}

pub fn runtime_websocket_read_http_connect_response(
    stream: &mut impl Read,
) -> io::Result<(u16, usize)> {
    const MAX_CONNECT_RESPONSE_BYTES: usize = 8192;
    let mut response = Vec::new();
    let mut buffer = [0u8; 512];
    loop {
        let read = stream.read(&mut buffer)?;
        if read == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "runtime websocket proxy closed before CONNECT response completed",
            ));
        }
        response.extend_from_slice(&buffer[..read]);
        if response.windows(4).any(|window| window == b"\r\n\r\n")
            || response.windows(2).any(|window| window == b"\n\n")
        {
            break;
        }
        if response.len() >= MAX_CONNECT_RESPONSE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "runtime websocket proxy CONNECT response is too large",
            ));
        }
    }
    let text = std::str::from_utf8(&response).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "runtime websocket proxy CONNECT response is not valid UTF-8",
        )
    })?;
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|status| status.parse::<u16>().ok())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "runtime websocket proxy CONNECT response is missing a status code",
            )
        })?;
    Ok((status, response.len()))
}

pub fn runtime_websocket_no_proxy_pattern_matches(pattern: &str, host: &str, port: u16) -> bool {
    check_proxy_text_bound(pattern);
    check_proxy_text_bound(host);
    no_proxy_pattern_matches(pattern, trim_host_brackets(host), port)
}

pub fn runtime_websocket_no_proxy_pattern_host_port(pattern: &str) -> (&str, Option<u16>) {
    check_proxy_text_bound(pattern);
    no_proxy_pattern_host_port(pattern)
}

pub fn runtime_websocket_normalize_host(host: &str) -> String {
    check_proxy_text_bound(host);
    trim_host_brackets(host).to_owned()
}

pub fn runtime_websocket_authority(host: &str, port: u16) -> String {
    check_proxy_text_bound(host);
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

#[track_caller]
fn check_proxy_text_bound(text: &str) {
    assert!(
        text.len() <= MAX_PROXY_TEXT_BYTES,
        "websocket proxy input exceeds 65536 bytes"
    );
}

fn trim_host_brackets(host: &str) -> &str {
    host.trim_matches(['[', ']'])
}

fn no_proxy_pattern_host_port(pattern: &str) -> (&str, Option<u16>) {
    if let Some(stripped) = pattern.strip_prefix('[')
        && let Some((host, rest)) = stripped.split_once(']')
    {
        let port = rest.strip_prefix(':').and_then(|value| value.parse().ok());
        return (host, port);
    }
    if let Some((host, port)) = pattern.split_once(':')
        && let Ok(port) = port.parse()
    {
        return (host, Some(port));
    }
    (pattern, None)
}

fn no_proxy_pattern_matches(pattern: &str, normalized_host: &str, port: u16) -> bool {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return false;
    }
    if pattern == "*" {
        return true;
    }
    let (pattern_host, pattern_port) = no_proxy_pattern_host_port(pattern);
    if pattern_port.is_some_and(|expected| expected != port) {
        return false;
    }
    let pattern_host = trim_host_brackets(pattern_host)
        .trim_start_matches('.')
        .as_bytes();
    let host = normalized_host.as_bytes();
    // A suffix must follow a DNS label separator and comparison folds ASCII only.
    host.eq_ignore_ascii_case(pattern_host)
        || host
            .len()
            .checked_sub(pattern_host.len() + 1)
            .is_some_and(|dot| {
                host[dot] == b'.' && host[dot + 1..].eq_ignore_ascii_case(pattern_host)
            })
}

#[cfg(test)]
#[path = "../tests/src/websocket_proxy.rs"]
mod tests;
