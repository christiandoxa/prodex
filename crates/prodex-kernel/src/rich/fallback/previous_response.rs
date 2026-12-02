use crate::{
    KernelError,
    json::{JsonKind, JsonNode, tree::JsonTree},
};

pub const PREVIOUS_RESPONSE_ERROR_MODE_STRUCTURED: i64 = 0;
pub const PREVIOUS_RESPONSE_ERROR_MODE_TEXT: i64 = 1;
pub const PREVIOUS_RESPONSE_ERROR_CLASS_NONE: i64 = 0;
pub const PREVIOUS_RESPONSE_ERROR_CLASS_NOT_FOUND: i64 = 1;
pub const PREVIOUS_RESPONSE_ERROR_CLASS_INVALID_ID: i64 = 2;
pub const PREVIOUS_RESPONSE_ERROR_CLASS_TOOL_CONTEXT: i64 = 3;
const PREVIOUS_RESPONSE_ERROR_MAX_BYTES: usize = 65_536;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviousResponsePlanInput {
    pub route: i64,
    pub previous_response_present: bool,
    pub has_turn_state_retry: bool,
    pub request_requires_previous_response_affinity: bool,
    pub trusted_previous_response_affinity: bool,
    pub request_turn_state_present: bool,
    pub previous_response_fresh_fallback_used: bool,
    pub fresh_fallback_shape: i64,
    pub retry_index: usize,
    pub has_session_affinity: bool,
}

impl Default for PreviousResponsePlanInput {
    fn default() -> Self {
        Self {
            route: 0,
            previous_response_present: false,
            has_turn_state_retry: false,
            request_requires_previous_response_affinity: false,
            trusted_previous_response_affinity: false,
            request_turn_state_present: false,
            previous_response_fresh_fallback_used: false,
            fresh_fallback_shape: -1,
            retry_index: 0,
            has_session_affinity: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviousResponsePlan {
    pub retry_reason: i64,
    pub retry_delay_ms: Option<u64>,
    pub chain_reason: i64,
    pub request_requires_locked_affinity: bool,
    pub stale_policy: i64,
    pub fresh_fail_closed: bool,
    pub fresh_blocked_without_affinity: bool,
    pub observability: i64,
    pub effective_shape: i64,
    pub websocket_requires_affinity: bool,
}

/// Borrowed field observations, without any host-owned alias selection.
#[derive(Debug, Clone, Copy, Default)]
pub struct PreviousResponseJsonObjectFields<'a> {
    pub error_type: Option<&'a str>,
    pub code: Option<&'a str>,
    pub param: Option<&'a str>,
    pub message: Option<&'a str>,
    pub detail: Option<&'a str>,
    pub error: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum PreviousResponseJsonOperation {
    Message = 0,
    InvalidId = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviousResponseJsonTextField {
    Message,
    Detail,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviousResponseJsonSelection {
    None,
    Message {
        object_index: usize,
        field: PreviousResponseJsonTextField,
    },
    DefaultNotFound,
    InvalidId(usize),
}

pub fn previous_response_json_search(
    nodes: &[JsonNode<'_>],
    fields: &[PreviousResponseJsonObjectFields<'_>],
    operation: PreviousResponseJsonOperation,
) -> Result<PreviousResponseJsonSelection, KernelError> {
    use PreviousResponseJsonSelection as Selection;
    use PreviousResponseJsonTextField as Field;

    if nodes.len() > 2048 || nodes.len() != fields.len() {
        return Err(KernelError::InvalidInput);
    }
    let tree = JsonTree::new(nodes, "")?;
    let mut pending = vec![0];
    while let Some(index) = pending.pop() {
        if matches!(nodes[index].kind, JsonKind::Object) {
            let row = fields[index];
            let text = [
                (Field::Message, row.message),
                (Field::Detail, row.detail),
                (Field::Error, row.error),
            ]
            .into_iter()
            .find_map(|(field, value)| value.map(|value| (field, value)));
            let class = previous_response_error_class(
                PREVIOUS_RESPONSE_ERROR_MODE_STRUCTURED,
                row.error_type,
                row.code,
                row.param,
                text.map(|(_, text)| text),
            )?;
            match (operation, class) {
                (
                    PreviousResponseJsonOperation::InvalidId,
                    PREVIOUS_RESPONSE_ERROR_CLASS_INVALID_ID,
                ) => return Ok(Selection::InvalidId(index)),
                (PreviousResponseJsonOperation::Message, class) => {
                    if let Some((field, _)) = text
                        && class != PREVIOUS_RESPONSE_ERROR_CLASS_NONE
                    {
                        return Ok(Selection::Message {
                            object_index: index,
                            field,
                        });
                    }
                    if class == PREVIOUS_RESPONSE_ERROR_CLASS_NOT_FOUND {
                        return Ok(Selection::DefaultNotFound);
                    }
                }
                (PreviousResponseJsonOperation::InvalidId, _) => {}
            }
        }
        let start = pending.len();
        pending.extend(tree.children(index));
        pending[start..].reverse();
    }
    Ok(Selection::None)
}

pub fn previous_response_text_message_span(text: &str) -> Result<Option<&str>, KernelError> {
    let text = text.trim();
    Ok((text_class(text) != PREVIOUS_RESPONSE_ERROR_CLASS_NONE).then_some(text))
}

pub fn previous_response_error_class(
    mode: i64,
    error_type: Option<&str>,
    code: Option<&str>,
    param: Option<&str>,
    message: Option<&str>,
) -> Result<i64, KernelError> {
    if [error_type, code, param, message]
        .into_iter()
        .flatten()
        .any(|field| field.len() > PREVIOUS_RESPONSE_ERROR_MAX_BYTES)
    {
        return Err(KernelError::InvalidInput);
    }
    let message = message.unwrap_or_default();
    match mode {
        PREVIOUS_RESPONSE_ERROR_MODE_TEXT => Ok(text_class(message)),
        PREVIOUS_RESPONSE_ERROR_MODE_STRUCTURED => {
            let invalid_request = error_type == Some("invalid_request_error");
            Ok(if code == Some("previous_response_not_found") {
                PREVIOUS_RESPONSE_ERROR_CLASS_NOT_FOUND
            } else if invalid_request && invalid_id_message(message) {
                PREVIOUS_RESPONSE_ERROR_CLASS_INVALID_ID
            } else if (invalid_request || param == Some("input")) && missing_tool_context(message) {
                PREVIOUS_RESPONSE_ERROR_CLASS_TOOL_CONTEXT
            } else {
                PREVIOUS_RESPONSE_ERROR_CLASS_NONE
            })
        }
        _ => Err(KernelError::InvalidInput),
    }
}

fn invalid_id_message(message: &str) -> bool {
    message
        .trim_matches([' ', '\t', '\r', '\n'])
        .eq_ignore_ascii_case("invalid `previous_response_id`.")
}

fn missing_tool_context(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    message.contains("no tool call found") || message.contains("no function call found")
}

fn text_class(text: &str) -> i64 {
    if invalid_id_message(text) {
        return PREVIOUS_RESPONSE_ERROR_CLASS_INVALID_ID;
    }
    let text = text.to_ascii_lowercase();
    if text.starts_with("previous_response_not_found")
        || text.starts_with("previous response") && text.contains("not found")
    {
        PREVIOUS_RESPONSE_ERROR_CLASS_NOT_FOUND
    } else if (text.starts_with("invalid_request_error:")
        || text.starts_with("no tool call found")
        || text.starts_with("no function call found"))
        && (text.contains("no tool call found") || text.contains("no function call found"))
    {
        PREVIOUS_RESPONSE_ERROR_CLASS_TOOL_CONTEXT
    } else {
        PREVIOUS_RESPONSE_ERROR_CLASS_NONE
    }
}

pub fn previous_response_plan(
    input: PreviousResponsePlanInput,
) -> Result<PreviousResponsePlan, KernelError> {
    if !(0..=1).contains(&input.route)
        || !(-1..=3).contains(&input.fresh_fallback_shape)
        || i64::try_from(input.retry_index).is_err()
    {
        return Err(KernelError::InvalidInput);
    }
    let websocket = input.route == 1;
    let websocket_requires_affinity = input.trusted_previous_response_affinity
        && input.previous_response_present
        && !input.request_turn_state_present;
    let requires_locked_affinity = input.request_requires_previous_response_affinity
        || websocket && websocket_requires_affinity;
    let locked_retry = websocket
        && input.request_requires_previous_response_affinity
        && !input.has_turn_state_retry;
    let retry_reason = if input.has_turn_state_retry {
        1
    } else if locked_retry {
        2
    } else {
        0
    };
    let fresh_fail_closed = input.previous_response_present
        || input.previous_response_fresh_fallback_used
        || requires_locked_affinity
        || input.fresh_fallback_shape != -1;
    let fresh_blocked_without_affinity =
        fresh_fail_closed && !input.has_turn_state_retry && !requires_locked_affinity;
    Ok(PreviousResponsePlan {
        retry_reason,
        retry_delay_ms: if retry_reason == 0 {
            None
        } else {
            [75, 200, 500].get(input.retry_index).copied()
        },
        chain_reason: if !websocket && input.has_turn_state_retry {
            1
        } else if locked_retry {
            2
        } else {
            0
        },
        request_requires_locked_affinity: requires_locked_affinity,
        stale_policy: match (input.previous_response_present, input.has_turn_state_retry) {
            (false, _) => 0,
            (true, true) => 1,
            (true, false) => 2,
        },
        fresh_fail_closed,
        fresh_blocked_without_affinity,
        observability: match (fresh_blocked_without_affinity, input.fresh_fallback_shape) {
            (false, _) => 0,
            (true, 3) => 2,
            (true, _) => 1,
        },
        effective_shape: if input.has_session_affinity && input.fresh_fallback_shape == 1 {
            2
        } else {
            input.fresh_fallback_shape
        },
        websocket_requires_affinity,
    })
}

#[cfg(test)]
#[path = "previous_response_json_search_tests.rs"]
mod json_tests;
#[cfg(test)]
#[path = "previous_response_text_span_tests.rs"]
mod text_tests;
