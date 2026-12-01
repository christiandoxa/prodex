use super::*;

pub(super) fn validate_mcp_request_headers(
    message: &serde_json::Map<String, Value>,
    method: &str,
    headers: &McpRequestHeaders,
) -> Option<Response<std::io::Cursor<Vec<u8>>>> {
    let params = message.get("params").and_then(Value::as_object);
    let body_version = request_body_protocol_version(method, params);
    let header_version = headers.protocol_version.as_deref();
    let requested_version = header_version.or(body_version);
    if requested_version.is_some_and(|version| !MCP_PROTOCOL_VERSIONS.contains(&version)) {
        return Some(mcp_json_error(
            400,
            request_id(message),
            MCP_ERROR_UNSUPPORTED_VERSION,
            "unsupported protocol version",
            Some(json!({
                "supported": MCP_PROTOCOL_VERSIONS,
                "requested": requested_version,
            })),
        ));
    }
    if let (Some(header), Some(body)) = (header_version, body_version)
        && header != body
    {
        return Some(header_mismatch(message, "protocol version header mismatch"));
    }
    let current = requested_version == Some(MCP_CURRENT_PROTOCOL_VERSION);
    if current && (header_version.is_none() || body_version.is_none()) {
        return Some(header_mismatch(
            message,
            "protocol version metadata is required",
        ));
    }
    let method_header = headers.mcp_method.as_deref();
    if (current || method_header.is_some()) && method_header != Some(method) {
        return Some(header_mismatch(message, "Mcp-Method header mismatch"));
    }
    if current && method == "tools/call" {
        let body_name = params
            .and_then(|params| params.get("name"))
            .and_then(Value::as_str);
        if headers.mcp_name.as_deref() != body_name {
            return Some(header_mismatch(message, "Mcp-Name header mismatch"));
        }
    }
    None
}

fn request_body_protocol_version<'a>(
    method: &str,
    params: Option<&'a serde_json::Map<String, Value>>,
) -> Option<&'a str> {
    if method == "initialize" {
        return params
            .and_then(|params| params.get("protocolVersion"))
            .and_then(Value::as_str);
    }
    params
        .and_then(|params| params.get("_meta"))
        .and_then(Value::as_object)
        .and_then(|meta| meta.get("io.modelcontextprotocol/protocolVersion"))
        .and_then(Value::as_str)
}

fn header_mismatch(
    message: &serde_json::Map<String, Value>,
    detail: &str,
) -> Response<std::io::Cursor<Vec<u8>>> {
    mcp_error_response(400, request_id(message), MCP_ERROR_HEADER_MISMATCH, detail)
}

pub(crate) fn mcp_origin_allowed(host: &str, origin: Option<&str>) -> bool {
    let Some(origin) = origin else {
        return true;
    };
    if origin.trim() != origin {
        return false;
    }
    let Ok(url) = url::Url::parse(origin) else {
        return false;
    };
    let local_http = host.starts_with("127.0.0.1:") && origin.strip_prefix("http://") == Some(host);
    let trusted_https = url.scheme() == "https"
        && url.port().is_none()
        && url.host_str().is_some_and(|actual| {
            !actual.is_empty()
                && (actual.eq_ignore_ascii_case(host)
                    || actual.eq_ignore_ascii_case("chatgpt.com")
                    || actual.eq_ignore_ascii_case("chat.openai.com"))
        });
    (local_http || trusted_https)
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.path(), "" | "/")
        && url.query().is_none()
        && url.fragment().is_none()
}

pub(crate) fn mcp_content_type_allowed(value: Option<&str>) -> bool {
    value.is_some_and(is_json_media_type)
}

pub(crate) fn mcp_accept_allowed(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.split(',').any(is_json_media_type))
}

fn is_json_media_type(value: &str) -> bool {
    value
        .split_once(';')
        .map_or(value, |(media_type, _)| media_type)
        .trim()
        .eq_ignore_ascii_case("application/json")
}

pub(super) fn mcp_json_nesting_within_limit(body: &[u8], limit: usize) -> bool {
    if body.len() > 16 * 1024 * 1024 {
        return false;
    }
    let mut depth = 0;
    let mut in_string = false;
    let mut escaped = false;
    for &byte in body {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' if depth == limit => return false,
            b'{' | b'[' => depth += 1,
            b'}' | b']' if depth == 0 => return false,
            b'}' | b']' => depth -= 1,
            _ => {}
        }
    }
    !in_string && depth == 0
}

pub(super) fn request_id(message: &serde_json::Map<String, Value>) -> Option<Value> {
    message
        .get("id")
        .and_then(|id| (id.is_string() || id.is_number()).then(|| id.clone()))
}

pub(crate) fn mcp_error_response(
    status: u16,
    id: Option<Value>,
    code: i64,
    message: &str,
) -> Response<std::io::Cursor<Vec<u8>>> {
    mcp_json_error(status, id, code, message, None)
}

fn mcp_json_error(
    status: u16,
    id: Option<Value>,
    code: i64,
    message: &str,
    data: Option<Value>,
) -> Response<std::io::Cursor<Vec<u8>>> {
    let mut rpc_error = json!({"code": code, "message": message});
    if let Some(data) = data {
        rpc_error["data"] = data;
    }
    json_response(status, json!({"jsonrpc":"2.0","id":id,"error":rpc_error}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_metadata_checks_versions_before_method_and_tool_names() {
        let message = json!({
            "id": 7,
            "params": {
                "name": "prodex_super_status",
                "_meta": {"io.modelcontextprotocol/protocolVersion": MCP_CURRENT_PROTOCOL_VERSION}
            }
        });
        let mut headers = McpRequestHeaders {
            protocol_version: Some("2099-01-01".into()),
            mcp_method: Some("tools/list".into()),
            mcp_name: Some("prodex_super_result".into()),
        };
        for (version, method_header, code, detail) in [
            (
                Some("2099-01-01"),
                Some("tools/list"),
                MCP_ERROR_UNSUPPORTED_VERSION,
                "unsupported protocol version",
            ),
            (
                Some("2025-11-25"),
                Some("tools/list"),
                MCP_ERROR_HEADER_MISMATCH,
                "protocol version header mismatch",
            ),
            (
                None,
                Some("tools/list"),
                MCP_ERROR_HEADER_MISMATCH,
                "protocol version metadata is required",
            ),
            (
                Some(MCP_CURRENT_PROTOCOL_VERSION),
                None,
                MCP_ERROR_HEADER_MISMATCH,
                "Mcp-Method header mismatch",
            ),
            (
                Some(MCP_CURRENT_PROTOCOL_VERSION),
                Some("tools/call"),
                MCP_ERROR_HEADER_MISMATCH,
                "Mcp-Name header mismatch",
            ),
        ] {
            headers.protocol_version = version.map(str::to_owned);
            headers.mcp_method = method_header.map(str::to_owned);
            let response =
                validate_mcp_request_headers(message.as_object().unwrap(), "tools/call", &headers)
                    .unwrap();
            assert_eq!(response.status_code().0, 400);
            let body: Value = serde_json::from_reader(response.into_reader()).unwrap();
            assert_eq!(body["id"], 7);
            assert_eq!(body["error"]["code"], code);
            assert_eq!(body["error"]["message"], detail);
        }

        headers.mcp_name = Some("prodex_super_status".into());
        assert!(
            validate_mcp_request_headers(message.as_object().unwrap(), "tools/call", &headers)
                .is_none()
        );
    }

    #[test]
    fn media_headers_and_json_nesting_preserve_request_limits() {
        assert!(mcp_content_type_allowed(Some(
            "\u{2003}APPLICATION/JSON\u{3000}; charset=utf-8"
        )));
        assert!(!mcp_content_type_allowed(None));
        assert!(mcp_accept_allowed(Some(
            "text/plain;q=0.2, \u{2003}application/json ; q=1"
        )));
        assert!(!mcp_accept_allowed(Some("text/plain")));

        let body = br#"{"text":"[{}]","items":[{}]}"#;
        assert!(mcp_json_nesting_within_limit(body, 3));
        assert!(!mcp_json_nesting_within_limit(body, 2));
        assert!(!mcp_json_nesting_within_limit(b"}", 64));
        assert!(!mcp_json_nesting_within_limit(b"{\"x\":\"abc\\", 64));
    }

    #[test]
    fn mcp_origin_policy_rejects_credential_ports_paths_queries_and_unicode_padding() {
        for (host, origin, allowed) in [
            ("example.com", "https://EXAMPLE.COM/", true),
            ("example.com", "https://example.com", true),
            ("localhost", "https://CHATGPT.COM/", true),
            ("localhost", "https://chat.openai.com/", true),
            ("localhost", "https://chatgpt.com.attacker/", false),
            ("example.com", "http://example.com/", false),
            ("example.com", "https://example.com:9443/", false),
            ("example.com", "https://user@example.com/", false),
            ("example.com", "https://user:pass@example.com/", false),
            ("example.com", "https://example.com/path", false),
            ("example.com", "https://example.com/?q=1", false),
            ("example.com", "https://example.com/#token", false),
            ("example.com", "\u{2003}https://example.com/", false),
            ("example.com", "https://example.com/\u{3000}", false),
            ("127.0.0.1:9876", "http://127.0.0.1:9876", true),
            ("127.0.0.1:9876", "http://127.0.0.1:9876/", false),
            ("127.0.0.1:9876", "http://127.0.0.1:9877", false),
            ("127.0.0.1:9876", "http://localhost:9876", false),
            ("localhost:9876", "http://localhost:9876", false),
            ("localhost", "not-an-origin", false),
        ] {
            assert_eq!(
                mcp_origin_allowed(host, Some(origin)),
                allowed,
                "{host:?}/{origin:?}",
            );
        }
        assert!(mcp_origin_allowed("localhost", None));
    }

    #[test]
    fn origin_policy_uses_ascii_casefold() {
        assert!(mcp_origin_allowed(
            "example.com",
            Some("https://EXAMPLE.COM/")
        ));
        assert!(mcp_origin_allowed(
            "127.0.0.1:9876",
            Some("http://127.0.0.1:9876")
        ));
        assert!(mcp_origin_allowed(
            "localhost",
            Some("https://CHATGPT.COM/")
        ));
        assert!(mcp_origin_allowed(
            "localhost",
            Some("https://chat.openai.com/")
        ));
        assert!(!mcp_origin_allowed(
            "example.com",
            Some(" https://example.com/")
        ));
        assert!(!mcp_origin_allowed(
            "example.com",
            Some("https://example.com/path")
        ));
    }
}
