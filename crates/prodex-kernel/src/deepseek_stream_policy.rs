//! Shared policy for DeepSeek stream tool calls and fallback identifiers.

use crate::KernelError;

use crate::json_scan::{skip_whitespace, strict::DEEPSEEK_ARGUMENTS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeepSeekSseToolEventPlan {
    pub add_item: bool,
    pub emit_argument_delta: bool,
}

/// Add each tool item once and emit argument deltas only for function calls.
pub fn deepseek_sse_tool_event_plan(
    already_added: bool,
    name: &str,
    argument_delta_present: bool,
) -> Result<DeepSeekSseToolEventPlan, KernelError> {
    Ok(DeepSeekSseToolEventPlan {
        add_item: !already_added,
        emit_argument_delta: argument_delta_present
            && stream_tool_kind(name)? == DeepSeekStreamToolKind::FunctionCall,
    })
}

/// Return unfinished tool-call positions in their original order.
pub fn deepseek_sse_pending_tool_positions(done: &[bool]) -> Result<Vec<usize>, KernelError> {
    Ok(done
        .iter()
        .enumerate()
        .filter_map(|(position, &done)| (!done).then_some(position))
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeepSeekStreamToolKind {
    ToolSearch,
    ApplyPatch,
    FunctionCall,
}

pub fn stream_tool_kind(name: &str) -> Result<DeepSeekStreamToolKind, KernelError> {
    use DeepSeekStreamToolKind::*;
    Ok(match name {
        "tool_search" => ToolSearch,
        "apply_patch" => ApplyPatch,
        _ => FunctionCall,
    })
}

/// Fallback identifier formats for streamed DeepSeek events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum DeepSeekStreamIdKind {
    ToolCall = 0,
    OutputText = 1,
    Response = 2,
}

pub fn stream_fallback_identifier(
    kind: DeepSeekStreamIdKind,
    provider: &str,
    request_id: u64,
    index: usize,
) -> Result<String, KernelError> {
    use DeepSeekStreamIdKind::*;
    Ok(match kind {
        ToolCall => format!("call_{provider}_{request_id}_{index}"),
        OutputText => format!("msg_{provider}_{request_id}"),
        Response => format!("resp_{provider}_{request_id}"),
    })
}

/// Match the generated response ID prefix for this provider.
pub fn stream_response_id_is_fallback(provider: &str, current: &str) -> Result<bool, KernelError> {
    Ok(current
        .strip_prefix("resp_")
        .and_then(|suffix| suffix.strip_prefix(provider))
        .is_some_and(|suffix| suffix.starts_with('_')))
}

/// Eligibility rules for streamed function objects, arguments, and signatures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum DeepSeekStreamDeltaMode {
    FunctionObject = 0,
    IncrementalArguments = 1,
    OptionalArgumentDelta = 2,
    ThoughtSignature = 3,
}

pub fn stream_delta_accepted(
    mode: DeepSeekStreamDeltaMode,
    value: Option<&str>,
    existing_tool_call: bool,
) -> Result<bool, KernelError> {
    use DeepSeekStreamDeltaMode::*;
    Ok(match mode {
        FunctionObject => value.is_some() || existing_tool_call,
        IncrementalArguments | OptionalArgumentDelta => value.is_some_and(|text| !text.is_empty()),
        ThoughtSignature => value.is_some_and(|text| !text.trim().is_empty()),
    })
}

/// The semantic result of streamed tool-call argument validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeepSeekStreamToolArgumentsPlan {
    Valid,
    MissingName,
    InvalidArguments,
}

/// Validate a streamed function name and its JSON argument fragment.
pub fn stream_tool_arguments_policy(
    name: Option<&str>,
    arguments: &str,
) -> Result<DeepSeekStreamToolArgumentsPlan, KernelError> {
    use DeepSeekStreamToolArgumentsPlan::*;
    Ok(if name.is_none_or(|name| name.trim().is_empty()) {
        MissingName
    } else if arguments.trim().is_empty()
        || DEEPSEEK_ARGUMENTS
            .consume_value(arguments.as_bytes(), 0)
            .is_some_and(|remaining| skip_whitespace(remaining).is_empty())
    {
        Valid
    } else {
        InvalidArguments
    })
}

#[cfg(test)]
mod tests {
    use super::{DeepSeekStreamToolArgumentsPlan, stream_tool_arguments_policy};

    #[test]
    fn stream_tool_arguments_policy_preserves_name_and_json_boundaries() {
        assert_eq!(
            stream_tool_arguments_policy(Some(" \u{2003}shell\u{3000} "), " {\"cmd\":1} ").unwrap(),
            DeepSeekStreamToolArgumentsPlan::Valid
        );
        assert_eq!(
            stream_tool_arguments_policy(Some(" \u{2003} \u{3000}"), "{} ").unwrap(),
            DeepSeekStreamToolArgumentsPlan::MissingName
        );
        assert_eq!(
            stream_tool_arguments_policy(Some("shell"), "{bad").unwrap(),
            DeepSeekStreamToolArgumentsPlan::InvalidArguments
        );
        assert_eq!(
            stream_tool_arguments_policy(Some("shell"), "{\"x\":\"\\uZZZZ\"}").unwrap(),
            DeepSeekStreamToolArgumentsPlan::InvalidArguments
        );
        assert_eq!(
            stream_tool_arguments_policy(Some("shell"), "01").unwrap(),
            DeepSeekStreamToolArgumentsPlan::InvalidArguments
        );
        assert_eq!(
            stream_tool_arguments_policy(Some("shell"), "   ").unwrap(),
            DeepSeekStreamToolArgumentsPlan::Valid
        );
        assert_eq!(
            stream_tool_arguments_policy(Some("shell"), " \u{2003}{} ").unwrap(),
            DeepSeekStreamToolArgumentsPlan::InvalidArguments
        );
    }
}

#[cfg(test)]
mod stream_item_semantics_tests {
    use super::*;

    #[test]
    fn deepseek_sse_event_planner_avoids_special_argument_streams_and_repeats() {
        for (name, added, fragment, add, emit) in [
            ("shell", false, true, true, true),
            ("shell", true, true, false, true),
            ("shell", false, false, true, false),
            ("tool_search", false, true, true, false),
            ("apply_patch", true, true, false, false),
            ("tool_search ", false, true, true, true),
            ("mcp__repo__東京🧭", false, true, true, true),
        ] {
            assert_eq!(
                deepseek_sse_tool_event_plan(added, name, fragment),
                Ok(DeepSeekSseToolEventPlan {
                    add_item: add,
                    emit_argument_delta: emit,
                }),
                "{name:?}/{added}/{fragment}",
            );
        }
    }

    #[test]
    fn deepseek_sse_completion_planner_retains_pending_order_and_no_duplicates() {
        for (flags, expected) in [
            (vec![], vec![]),
            (vec![true], vec![]),
            (vec![false], vec![0]),
            (vec![true, false, true, false], vec![1, 3]),
            (vec![false, false, false], vec![0, 1, 2]),
        ] {
            assert_eq!(deepseek_sse_pending_tool_positions(&flags), Ok(expected));
        }
    }

    #[test]
    fn tool_kind_discriminates_exact_names_only() {
        assert_eq!(
            stream_tool_kind("tool_search"),
            Ok(DeepSeekStreamToolKind::ToolSearch)
        );
        assert_eq!(
            stream_tool_kind("apply_patch"),
            Ok(DeepSeekStreamToolKind::ApplyPatch)
        );
        for name in ["tool_search ", "Apply_Patch", "mcp__foo", "", "🧭"] {
            assert_eq!(
                stream_tool_kind(name),
                Ok(DeepSeekStreamToolKind::FunctionCall)
            );
        }
    }

    #[test]
    fn fallback_ids_keep_unsigned_decimal_and_unicode_values() {
        for (kind, index, expected) in [
            (DeepSeekStreamIdKind::ToolCall, 7, "call_東京_42_7"),
            (DeepSeekStreamIdKind::OutputText, 7, "msg_東京_42"),
            (DeepSeekStreamIdKind::Response, 7, "resp_東京_42"),
        ] {
            assert_eq!(
                stream_fallback_identifier(kind, "東京", 42, index),
                Ok(expected.to_owned()),
            );
        }
        assert_eq!(
            stream_fallback_identifier(DeepSeekStreamIdKind::ToolCall, "a", u64::MAX, usize::MAX,),
            Ok(format!("call_a_{}_{}", u64::MAX, usize::MAX)),
        );
        assert_eq!(
            stream_fallback_identifier(DeepSeekStreamIdKind::Response, "", 0, 0),
            Ok("resp__0".to_owned()),
        );
    }
}

#[cfg(test)]
mod stream_delta_semantics_tests {
    use super::*;

    #[test]
    fn response_id_fallback_only_accepts_exact_provider_prefix() {
        for (provider, current, expected) in [
            ("deepseek", "resp_deepseek_7", true),
            ("deepseek", "resp_deepseek_", true),
            ("deepseek", "resp_deepseek", false),
            ("deepseek", "resp_deepseek2_7", false),
            ("deepseek", "chatcmpl_1", false),
            ("東京", "resp_東京_42", true),
            ("東京", "resp_東京42", false),
            ("", "resp__1", true),
        ] {
            assert_eq!(
                stream_response_id_is_fallback(provider, current),
                Ok(expected)
            );
        }
    }

    #[test]
    fn deepseek_delta_policy_keeps_only_safe_segments() {
        use DeepSeekStreamDeltaMode::*;
        assert_eq!(
            stream_delta_accepted(FunctionObject, Some(""), false),
            Ok(true)
        );
        assert_eq!(
            stream_delta_accepted(FunctionObject, None, false),
            Ok(false)
        );
        assert_eq!(stream_delta_accepted(FunctionObject, None, true), Ok(true));
        assert_eq!(
            stream_delta_accepted(IncrementalArguments, Some(""), false),
            Ok(false)
        );
        assert_eq!(
            stream_delta_accepted(IncrementalArguments, Some("{}"), false),
            Ok(true)
        );
        assert_eq!(
            stream_delta_accepted(OptionalArgumentDelta, None, false),
            Ok(false)
        );
        assert_eq!(
            stream_delta_accepted(OptionalArgumentDelta, Some(""), false),
            Ok(false)
        );
        assert_eq!(
            stream_delta_accepted(OptionalArgumentDelta, Some("🧭"), false),
            Ok(true)
        );
        assert_eq!(
            stream_delta_accepted(ThoughtSignature, Some("  \u{3000}"), false),
            Ok(false)
        );
        assert_eq!(
            stream_delta_accepted(ThoughtSignature, Some(" sig_🧭 "), false),
            Ok(true)
        );
        assert_eq!(
            stream_delta_accepted(ThoughtSignature, None, false),
            Ok(false)
        );
    }
}
