use super::error_policy::{Class, code_class};
use super::{RUNTIME_ERROR_SESSION_USAGE_LIMIT_MAX_BYTES, RuntimeUsageLimitInputFormat};
use crate::KernelError;
use crate::json_scan::{raw, root_value_span};

const LEGACY_MARKER: &str = "you've hit your usage limit. upgrade to pro (https://chatgpt.com/explore/pro), visit https://chatgpt.com/codex/settings/usage to purchase more credits or try again at 5:08 pm.";
const MAX_NODES: usize = 2048;

pub fn runtime_session_usage_limit_marker(
    input: &str,
    format: RuntimeUsageLimitInputFormat,
) -> Result<bool, KernelError> {
    if input.len() > RUNTIME_ERROR_SESSION_USAGE_LIMIT_MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    if format == RuntimeUsageLimitInputFormat::PlainText {
        return Ok(input.trim().eq_ignore_ascii_case(LEGACY_MARKER));
    }
    Ok(root_value_span(input.as_bytes()).is_some_and(|span| event_matches(&input[span])))
}

fn event_matches(input: &str) -> bool {
    let [kind, payload, error] = raw::last_members(input, ["type", "payload", "error"]);
    match kind {
        Some(r#""event_msg""#) => payload.is_some_and(payload_matches),
        Some(r#""error""# | r#""response.failed""#) => json_matches(input),
        _ if error.is_some() => json_matches(input),
        _ => false,
    }
}

fn payload_matches(payload: &str) -> bool {
    let [kind, message, error] = raw::last_members(payload, ["type", "message", "error"]);
    let kind = kind.and_then(raw::string_body);
    let message = message.and_then(raw::string_body);
    match kind {
        Some(kind) if kind.eq_ignore_ascii_case("error") => {
            message.is_some_and(usage_text) || json_matches(payload)
        }
        Some(_) => false,
        None => {
            message.is_some_and(|text| text.eq_ignore_ascii_case(LEGACY_MARKER))
                || (error.is_some() || direct_quota_code(payload)) && json_matches(payload)
        }
    }
}

fn direct_quota_code(object: &str) -> bool {
    raw::last_members(
        object,
        [
            "code",
            "type",
            "status",
            "reason",
            "error",
            "codex_error_info",
        ],
    )
    .into_iter()
    .flatten()
    .filter_map(raw::string_body)
    .map(str::trim)
    .any(|code| {
        code.eq_ignore_ascii_case("usage_limit_exceeded") || code_class(code) == Some(Class::Quota)
    })
}

fn usage_text(text: &str) -> bool {
    let text = text.trim();
    [
        "the usage limit has been reached",
        "usage limit has been reached",
    ]
    .iter()
    .any(|phrase| text.eq_ignore_ascii_case(phrase))
        || [
            "you've hit your usage limit",
            "you have hit your usage limit",
            "your workspace is out of credits",
            "you hit your spend cap",
        ]
        .iter()
        .any(|prefix| {
            text.as_bytes()
                .get(..prefix.len())
                .is_some_and(|value| value.eq_ignore_ascii_case(prefix.as_bytes()))
        })
}

fn json_matches(input: &str) -> bool {
    let mut nodes = vec![input];
    for _ in 0..MAX_NODES {
        let Some(node) = nodes.pop() else { break };
        let start = nodes.len();
        let available = MAX_NODES - start;
        if node.starts_with('{') {
            let [role, kind, message, detail, error] =
                raw::last_members(node, ["role", "type", "message", "detail", "error"]);
            if role.is_some()
                || matches!(
                    kind.and_then(raw::string_body),
                    Some(
                        "message"
                            | "user_message"
                            | "assistant_message"
                            | "agent_message"
                            | "response.output_text.delta"
                            | "response.output_text.done"
                    )
                )
            {
                continue;
            }
            if direct_quota_code(node)
                || [message, detail, error]
                    .into_iter()
                    .flatten()
                    .filter_map(raw::string_body)
                    .any(usage_text)
            {
                return true;
            }
            let Ok(fields) = raw::object_members(node, 1) else {
                return false;
            };
            nodes.extend(
                fields
                    .filter_map(Result::ok)
                    .filter_map(|(key, value)| {
                        (!matches!(key, r#""content""# | r#""text""# | r#""delta""#))
                            .then_some(value)
                    })
                    .take(available),
            );
        } else if node.starts_with('[') {
            let Ok(items) = raw::array_entries(node, 1) else {
                return false;
            };
            nodes.extend(items.filter_map(Result::ok).take(available));
        }
        nodes[start..].reverse();
    }
    false
}
