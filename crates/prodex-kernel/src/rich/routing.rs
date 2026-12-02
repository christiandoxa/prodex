use crate::KernelError;
use std::borrow::Cow;

const HTTP_ONLY_PREFIX: &str = "/_prodex/http";
const PROXY_MOUNT: &str = "/backend-api/prodex";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeProxyPathPlan {
    /// Bytes occupied by the optional transport-local HTTP-only prefix.
    pub http_only_prefix_len: usize,
    pub mount_suffix_start: Option<usize>,
    pub path_end: usize,
    pub query_mark: Option<usize>,
    pub responses: bool,
    pub chat_completions: bool,
    pub compact: bool,
    pub realtime_call: bool,
    pub realtime_websocket: bool,
    pub route_kind: i64,
    pub long_lived: bool,
}

/// Normalizes a runtime proxy mount path using Unicode trim and slash boundaries.
pub fn runtime_proxy_mount_path(mount_path: &str) -> Result<String, KernelError> {
    if mount_path.len() >= i64::MAX as usize {
        return Err(KernelError::InvalidInput);
    }
    let mount = mount_path.trim();
    if matches!(mount, "" | "/") {
        return Ok(String::new());
    }
    let mount = mount.trim_matches('/');
    let mut normalized = String::with_capacity(mount.len() + 1);
    normalized.push('/');
    normalized.push_str(mount);
    Ok(normalized)
}

/// Escapes dot-only URL path segments before forwarding a runtime request.
pub fn runtime_proxy_escape_dot_segments(
    path_and_query: &str,
) -> Result<Cow<'_, str>, KernelError> {
    let max_output_length = path_and_query
        .len()
        .checked_mul(5)
        .ok_or(KernelError::InvalidInput)?;
    i64::try_from(max_output_length).map_err(|_| KernelError::InvalidInput)?;
    let path_end = path_and_query.find('?').unwrap_or(path_and_query.len());
    let path = &path_and_query[..path_end];
    let mut escaped = String::new();
    let mut copied = 0;
    let mut offset = 0;
    for part in path.split_inclusive('/') {
        let segment = part.strip_suffix('/').unwrap_or(part);
        let replacement = match segment {
            "." | "%2e" | "%2E" => Some("%252e"),
            ".." | ".%2e" | ".%2E" | "%2e." | "%2E." | "%2e%2e" | "%2e%2E" | "%2E%2e"
            | "%2E%2E" => Some("%252e%252e"),
            _ => None,
        };
        if let Some(replacement) = replacement {
            escaped.push_str(&path[copied..offset]);
            escaped.push_str(replacement);
            copied = offset + segment.len();
        }
        offset += part.len();
    }
    if escaped.is_empty() {
        return Ok(Cow::Borrowed(path_and_query));
    }
    escaped.push_str(&path_and_query[copied..]);
    Ok(Cow::Owned(escaped))
}

fn mount_suffix_start(path: &str) -> Option<usize> {
    let suffix = path.strip_prefix(PROXY_MOUNT)?;
    if !suffix.is_empty() && !suffix.starts_with('/') {
        return None;
    }
    // A legacy mount strips its version only when another segment follows.
    let legacy_offset = suffix
        .strip_prefix("/v")
        .and_then(|suffix| suffix.split_once('/'))
        .filter(|(version, _)| {
            version
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'.')
                && version.bytes().any(|byte| byte.is_ascii_digit())
        })
        .map_or(0, |(version, _)| 2 + version.len());
    Some(PROXY_MOUNT.len() + legacy_offset)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeProviderRoutePlan {
    /// -1 unsupported, 0 responses, 1 compact, 2 chat, 3 messages,
    /// 4 embeddings, 5 models list, 6 models single.
    pub route_kind: i64,
    pub model_id_range: Option<(usize, usize)>,
    pub path_end: usize,
}

pub fn runtime_provider_route_plan(
    path_and_query: &str,
) -> Result<RuntimeProviderRoutePlan, KernelError> {
    let path_end = path_and_query.find('?').unwrap_or(path_and_query.len());
    let path = &path_and_query[..path_end];
    let path = path.strip_prefix("/v1").unwrap_or(path);
    let model_id_range = path
        .strip_prefix("/models/")
        .filter(|id| !id.is_empty())
        .map(|id| (path_end - id.len(), path_end));
    let route_kind = match path {
        "/responses" => 0,
        "/responses/compact" => 1,
        "/chat/completions" => 2,
        "/messages" => 3,
        "/embeddings" => 4,
        "/models" => 5,
        _ if model_id_range.is_some() => 6,
        _ => -1,
    };
    Ok(RuntimeProviderRoutePlan {
        route_kind,
        model_id_range,
        path_end,
    })
}

pub fn runtime_proxy_path_plan(
    path_and_query: &str,
    websocket: bool,
) -> Result<RuntimeProxyPathPlan, KernelError> {
    let query_mark = path_and_query.find('?');
    let path_end = query_mark.unwrap_or(path_and_query.len());
    let path = &path_and_query[..path_end];
    let http_only_prefix_len = if path
        .strip_prefix(HTTP_ONLY_PREFIX)
        .is_some_and(|suffix| suffix.starts_with('/'))
    {
        HTTP_ONLY_PREFIX.len()
    } else {
        0
    };
    let mount_suffix_start = mount_suffix_start(&path[http_only_prefix_len..])
        .map(|offset| http_only_prefix_len + offset);
    let effective = &path[mount_suffix_start.unwrap_or(http_only_prefix_len)..];

    let responses = effective.ends_with("/codex/responses")
        || mount_suffix_start.is_some() && effective == "/responses";
    let chat_completions = effective.ends_with("/chat/completions");
    let compact = effective.ends_with("/responses/compact");
    let live = effective.ends_with("/live");
    let realtime_call = live || effective.ends_with("/realtime/calls");
    let realtime_websocket = live
        || effective.ends_with("/realtime")
        || effective
            .rsplit_once("/live/")
            .is_some_and(|(_, call)| !call.is_empty() && !call.contains('/'));
    let route_kind = if websocket {
        2
    } else if compact {
        1
    } else if responses || chat_completions {
        0
    } else {
        3
    };
    Ok(RuntimeProxyPathPlan {
        http_only_prefix_len,
        mount_suffix_start,
        path_end,
        query_mark,
        responses,
        chat_completions,
        compact,
        realtime_call,
        realtime_websocket,
        route_kind,
        long_lived: websocket || responses || chat_completions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_proxy_transport_path_plan_keeps_original_byte_offsets() {
        let mount = "/_prodex/http/backend-api/prodex/v0.2";
        let suffix = "/live/live/例";
        let path = format!("{mount}{suffix}?query=/responses");
        let end = mount.len() + suffix.len();
        assert_eq!(
            runtime_proxy_path_plan(&path, true),
            Ok(RuntimeProxyPathPlan {
                http_only_prefix_len: "/_prodex/http".len(),
                mount_suffix_start: Some(mount.len()),
                path_end: end,
                query_mark: Some(end),
                responses: false,
                chat_completions: false,
                compact: false,
                realtime_call: false,
                realtime_websocket: true,
                route_kind: 2,
                long_lived: true,
            }),
        );
    }

    #[test]
    fn runtime_provider_route_plan_uses_original_model_id_bytes() {
        let prefix = "/v1/models/";
        let model = "例/group%2fmodel";
        let path = format!("{prefix}{model}?trace=1");
        let end = prefix.len() + model.len();
        assert_eq!(
            runtime_provider_route_plan(&path),
            Ok(RuntimeProviderRoutePlan {
                route_kind: 6,
                model_id_range: Some((prefix.len(), end)),
                path_end: end,
            }),
        );
    }
}
