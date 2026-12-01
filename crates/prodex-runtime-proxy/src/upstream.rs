use crate::runtime_proxy_normalize_openai_path;
use prodex_mojo_core::rich::{runtime_proxy_escape_dot_segments, runtime_proxy_header_skip_kind};
use std::borrow::Cow;

/// Validate the gateway's origin-form target before routing or capturing the body.
pub fn request_target_is_valid(target: &str) -> bool {
    const MAX_TARGET_BYTES: usize = 8 * 1024;
    if target.len() > MAX_TARGET_BYTES
        || !target.starts_with('/')
        || target
            .bytes()
            .any(|byte| !byte.is_ascii_graphic() || byte == b'#')
    {
        return false;
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path.contains('\\')
        || path.contains("//")
        || path.split('/').any(|segment| matches!(segment, "." | ".."))
    {
        return false;
    }
    percent_escapes_are_valid(path, |byte| {
        byte.is_ascii_graphic() && !matches!(byte, b'/' | b'\\' | b'%' | b'?' | b'#' | b'.')
    }) && percent_escapes_are_valid(query, |_| true)
}

fn percent_escapes_are_valid(value: &str, allow_decoded: impl Fn(u8) -> bool) -> bool {
    let mut bytes = value.bytes();
    while bytes.by_ref().any(|byte| byte == b'%') {
        let (Some(high), Some(low)) = (
            bytes.next().and_then(|byte| char::from(byte).to_digit(16)),
            bytes.next().and_then(|byte| char::from(byte).to_digit(16)),
        ) else {
            return false;
        };
        if !allow_decoded(((high << 4) | low) as u8) {
            return false;
        }
    }
    true
}

pub fn runtime_proxy_upstream_url(base_url: &str, path_and_query: &str) -> String {
    let base_url = base_url.trim_end_matches('/');
    let normalized_path_and_query = runtime_proxy_normalize_openai_path(path_and_query);
    let normalized_path_and_query =
        runtime_escape_url_path_dot_segments(normalized_path_and_query.as_ref());
    if base_url.ends_with("/backend-api")
        && let Some(suffix) = normalized_path_and_query
            .as_ref()
            .strip_prefix("/backend-api")
            .filter(|suffix| suffix.is_empty() || suffix.starts_with('/'))
    {
        return format!("{base_url}{suffix}");
    }
    if normalized_path_and_query.starts_with('/') {
        return format!("{base_url}{normalized_path_and_query}");
    }
    format!("{base_url}/{normalized_path_and_query}")
}

pub fn runtime_escape_url_path_dot_segments(path_and_query: &str) -> Cow<'_, str> {
    runtime_proxy_escape_dot_segments(path_and_query)
        .expect("Mojo runtime dot-segment escaping returned invalid output")
}

pub fn is_runtime_transport_local_request_header(name: &str) -> bool {
    runtime_proxy_header_skip_kind(name)
        .expect("Mojo runtime header policy returned invalid output")
        == 1
}

pub fn is_prodex_internal_request_header(name: &str) -> bool {
    runtime_proxy_header_skip_kind(name)
        .expect("Mojo runtime header policy returned invalid output")
        == 2
}

pub fn should_skip_runtime_request_header(name: &str) -> bool {
    runtime_proxy_header_skip_kind(name)
        .expect("Mojo runtime header policy returned invalid output")
        != 0
}

pub fn runtime_forward_request_headers<'a>(
    headers: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<(&'a str, &'a str)> {
    let headers = headers.into_iter().collect::<Vec<_>>();
    let connection_headers = runtime_connection_header_tokens(headers.iter().copied());
    headers
        .into_iter()
        .filter(|(name, _)| {
            !runtime_header_name_matches_connection_token(name, &connection_headers)
        })
        .filter(|(name, _)| !should_skip_runtime_request_header(name))
        .collect()
}

pub fn runtime_connection_header_tokens<'a>(
    headers: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<String> {
    headers
        .into_iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("connection"))
        .flat_map(|(_, value)| runtime_connection_value_tokens(value))
        .map(str::to_owned)
        .collect()
}

pub(crate) fn runtime_connection_value_tokens(value: &str) -> impl Iterator<Item = &str> {
    value.split(',').map(str::trim).filter(|token| {
        !token.is_empty()
            && token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^`_|~".contains(&byte))
    })
}

pub fn runtime_header_name_matches_connection_token(name: &str, tokens: &[String]) -> bool {
    let name = name.trim();
    tokens.iter().any(|token| token.eq_ignore_ascii_case(name))
}

#[cfg(test)]
pub(crate) fn runtime_proxy_effective_user_agent(headers: &[(String, String)]) -> Option<&str> {
    headers.iter().find_map(|(name, value)| {
        name.eq_ignore_ascii_case("user-agent")
            .then_some(value.as_str())
            .filter(|value| !value.is_empty())
    })
}

#[cfg(test)]
#[path = "../tests/src/upstream.rs"]
mod tests;
