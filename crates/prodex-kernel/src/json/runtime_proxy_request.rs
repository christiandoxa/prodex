//! Classify continuation input without copying message contents.

use crate::KernelError;
use crate::json_scan::{
    raw::{array_entries, last_member, string_body, trim_start},
    scan_value, skip_whitespace,
    strict::consume_unicode_unit,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeProxyRequestShapePlan {
    pub requires_previous_response_affinity: bool,
    pub fresh_fallback_shape: Option<i64>,
    pub reconstructable_full_history: bool,
}

fn nonblank(token: &str) -> bool {
    let Some(mut value) = string_body(token) else {
        return false;
    };
    while let Some(first) = value.chars().next() {
        value = &value[first.len_utf8()..];
        if first != '\\' {
            if !first.is_whitespace() {
                return true;
            }
            continue;
        }
        match value.as_bytes().split_first() {
            Some((b't' | b'n' | b'r' | b'f', _)) => value = &value[1..],
            Some((b'u', digits)) => {
                let Some((unit, tail)) = consume_unicode_unit(digits) else {
                    return false;
                };
                // The raw shape scan preserves a nonblank signal for lone UTF-16 units.
                if char::from_u32(u32::from(unit))
                    .is_none_or(|character| !character.is_whitespace())
                {
                    return true;
                }
                value = &value[value.len() - tail.len()..];
            }
            Some(_) => return true,
            None => return false,
        }
    }
    false
}

pub fn runtime_proxy_request_shape(
    raw: &str,
    session_present: bool,
) -> Result<RuntimeProxyRequestShapePlan, KernelError> {
    let raw = trim_start(raw);
    let tail = scan_value(raw.as_bytes(), 0)
        .filter(|tail| raw.starts_with('{') && skip_whitespace(tail).is_empty())
        .ok_or(KernelError::InvalidInput)?;
    let root = &raw[..raw.len() - tail.len()];
    let previous_present = last_member(root, "previous_response_id").is_some_and(nonblank);
    let mut has_tool_output = false;
    let mut has_other_input = false;
    let mut saw_user = false;
    let mut reconstructable_full_history = false;

    if let Some(input) = last_member(root, "input").filter(|input| input.starts_with('[')) {
        let mut items = array_entries(input, 0)?.peekable();
        while let Some(item) = items.next() {
            let item = item?;
            let kind = last_member(item, "type").and_then(string_body);
            let role = last_member(item, "role").and_then(string_body);
            let tool_output = kind.is_some_and(|kind| kind.ends_with("_call_output"))
                && last_member(item, "call_id").is_some_and(nonblank);
            has_tool_output |= tool_output;
            has_other_input |= !tool_output;

            // A reconstructable prefix must leave a later item to continue from.
            reconstructable_full_history |= items.peek().is_some()
                && (kind == Some("compaction")
                    || saw_user && (role == Some("assistant") || kind == Some("function_call")));
            saw_user |= role == Some("user");
        }
    }

    let fresh_fallback_shape = match (previous_present, has_other_input, has_tool_output) {
        (false, _, _) => None,
        (true, true, _) => Some(1),
        (true, false, true) => Some(0),
        (true, false, false) if session_present => Some(2),
        (true, false, false) => Some(3),
    };
    Ok(RuntimeProxyRequestShapePlan {
        requires_previous_response_affinity: previous_present && has_tool_output,
        fresh_fallback_shape,
        reconstructable_full_history,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_proxy_request_shape_preserves_affinity_and_history_order() {
        let request = r#"{"previous_response_id":"old","input":[{"role":"user"},{"type":"function_call"},{"type":"function_call_output","call_id":"call-1"}]}"#;
        assert_eq!(
            runtime_proxy_request_shape(request, false),
            Ok(RuntimeProxyRequestShapePlan {
                requires_previous_response_affinity: true,
                fresh_fallback_shape: Some(1),
                reconstructable_full_history: true,
            })
        );
        let last = r#"{"input":[{"role":"user"},{"type":"function_call","role":"assistant"}]}"#;
        assert_eq!(
            runtime_proxy_request_shape(last, true),
            Ok(RuntimeProxyRequestShapePlan {
                requires_previous_response_affinity: false,
                fresh_fallback_shape: None,
                reconstructable_full_history: false,
            })
        );
    }

    #[test]
    fn runtime_proxy_request_shape_preserves_raw_duplicate_and_whitespace_rules() {
        let request = r#"{"previous_response_id":"old","previous_response_id":" \t\u1680 ","input":[{"type":"compaction"},{}]}"#;
        assert_eq!(
            runtime_proxy_request_shape(request, true),
            Ok(RuntimeProxyRequestShapePlan {
                requires_previous_response_affinity: false,
                fresh_fallback_shape: None,
                reconstructable_full_history: true,
            })
        );
    }
}
