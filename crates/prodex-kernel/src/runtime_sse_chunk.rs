//! Bounded framing and event decisions for SSE streams.

use crate::KernelError;

const MAX_BOUNDARIES: usize = 256;

/// Sentinel stored in the first data line of a malformed SSE event.
pub const SSE_INVALID_DATA_MARKER: &str = "\0prodex-invalid-sse-data";

/// The requested event-buffer decision.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseEventStateOperation {
    Emit = 0,
    IncomingData = 1,
    ParsePayload = 2,
}

/// Actions to apply to the original host-owned data-line buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseEventStateAction {
    Empty,
    Discard,
    Emit,
    MarkInvalid,
    IgnoreIncoming,
    AppendIncoming,
}

pub fn sse_event_state_action(
    data_lines: &[String],
    operation: SseEventStateOperation,
    incoming_utf8_valid: bool,
) -> Result<SseEventStateAction, KernelError> {
    let first = data_lines.first().map(String::as_str);
    let poisoned = first == Some(SSE_INVALID_DATA_MARKER);
    Ok(match operation {
        SseEventStateOperation::IncomingData if !incoming_utf8_valid => {
            SseEventStateAction::MarkInvalid
        }
        SseEventStateOperation::IncomingData if poisoned => SseEventStateAction::IgnoreIncoming,
        SseEventStateOperation::IncomingData => SseEventStateAction::AppendIncoming,
        SseEventStateOperation::Emit | SseEventStateOperation::ParsePayload if first.is_none() => {
            SseEventStateAction::Empty
        }
        SseEventStateOperation::Emit | SseEventStateOperation::ParsePayload if poisoned => {
            SseEventStateAction::Discard
        }
        SseEventStateOperation::Emit | SseEventStateOperation::ParsePayload => {
            SseEventStateAction::Emit
        }
    })
}

/// Return the first source index for each unique response ID in byte order.
pub fn response_id_sort_unique(ids: &[&str]) -> Result<Vec<usize>, KernelError> {
    if ids.len() > 1_048_576 {
        return Err(KernelError::InvalidInput);
    }
    let mut indices = Vec::new();
    indices
        .try_reserve_exact(ids.len())
        .map_err(|_| KernelError::Capacity)?;
    indices.extend(0..ids.len());
    indices.sort_unstable_by_key(|&index| (ids[index], index));
    indices.dedup_by(|left, right| ids[*left] == ids[*right]);
    Ok(indices)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseChunkLinePlan {
    pub newlines: Vec<usize>,
    pub consumed: usize,
}

/// Returns at most 256 ordered newline offsets with a positive consumed
/// byte count. The caller applies the plan without rescanning SSE bytes.
pub fn newline_plan(chunk: &[u8]) -> Result<SseChunkLinePlan, KernelError> {
    if chunk.is_empty() {
        return Err(KernelError::InvalidInput);
    }
    let mut offsets = [0; MAX_BOUNDARIES];
    let mut count = 0;
    let mut consumed = chunk.len();
    for (index, &byte) in chunk.iter().enumerate() {
        if byte == b'\n' {
            offsets[count] = index;
            count += 1;
            if count == MAX_BOUNDARIES {
                consumed = index + 1;
                break;
            }
        }
    }
    let mut newlines = Vec::new();
    newlines
        .try_reserve_exact(count)
        .map_err(|_| KernelError::Capacity)?;
    newlines.extend_from_slice(&offsets[..count]);
    Ok(SseChunkLinePlan { newlines, consumed })
}

/// Join data bodies with LF and strip repeated BOMs from the first body.
pub fn payload_text(data_lines: &[String]) -> Result<String, KernelError> {
    let (first, rest) = data_lines.split_first().ok_or(KernelError::InvalidInput)?;
    let capacity = data_lines
        .iter()
        .try_fold(0usize, |sum, line| {
            sum.checked_add(line.len())?.checked_add(1)
        })
        .ok_or(KernelError::InvalidInput)?;
    i64::try_from(capacity).map_err(|_| KernelError::InvalidInput)?;
    let mut output = String::new();
    output
        .try_reserve_exact(capacity)
        .map_err(|_| KernelError::Capacity)?;
    output.push_str(first.trim_start_matches('\u{feff}'));
    for line in rest {
        output.push('\n');
        output.push_str(line);
    }
    Ok(output)
}

/// Shared provider SSE JSON frame strategy after the caller parses the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseJsonFrameDecision {
    Joined,
    Separate,
    Accumulate,
    LimitExceeded,
}

pub fn sse_json_frame_decision(
    joined_valid: bool,
    separate_valid: bool,
    accumulated_bytes: usize,
    fragment_bytes: usize,
    max_bytes: usize,
) -> Result<SseJsonFrameDecision, KernelError> {
    Ok(if joined_valid {
        SseJsonFrameDecision::Joined
    } else if separate_valid {
        SseJsonFrameDecision::Separate
    } else if accumulated_bytes
        .checked_add(fragment_bytes)
        .is_none_or(|bytes| bytes > max_bytes)
    {
        SseJsonFrameDecision::LimitExceeded
    } else {
        SseJsonFrameDecision::Accumulate
    })
}

/// SSE retry flags for the caller's classified pre-commit error action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SseFailureFlags {
    pub quota_blocked: bool,
    pub rate_limited: bool,
    pub overloaded: bool,
}

pub fn failure_flags(class_tag: i64, action_tag: i64) -> Result<SseFailureFlags, KernelError> {
    if !(0..=5).contains(&class_tag) || !(0..=2).contains(&action_tag) {
        return Err(KernelError::InvalidInput);
    }
    Ok(SseFailureFlags {
        quota_blocked: (class_tag, action_tag) == (1, 1),
        rate_limited: (class_tag, action_tag) == (2, 2),
        overloaded: matches!((class_tag, action_tag), (3, 1) | (4 | 5, 2)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_json_frame_plan_preserves_joined_separate_and_partial_precedence() {
        use SseJsonFrameDecision::*;
        for (joined, separate, accumulated, fragment, max, expected) in [
            (true, true, 10, 400, 12, Joined),
            (true, false, 10, 400, 12, Joined),
            (false, true, 10, 400, 12, Separate),
            (false, false, 0, 11, 12, Accumulate),
            (false, false, 1, 11, 12, Accumulate),
            (false, false, 2, 11, 12, LimitExceeded),
            (false, false, usize::MAX, 1, usize::MAX, LimitExceeded),
            (false, false, 0, 0, 0, Accumulate),
        ] {
            assert_eq!(
                sse_json_frame_decision(joined, separate, accumulated, fragment, max),
                Ok(expected),
                "{joined}/{separate}/{accumulated}/{fragment}/{max}",
            );
        }
    }

    #[test]
    fn sse_failure_flags_cover_all_error_class_action_combinations() {
        for class_tag in 0..=5 {
            for action_tag in 0..=2 {
                let plan = failure_flags(class_tag, action_tag).unwrap();
                assert_eq!(
                    plan.quota_blocked,
                    class_tag == 1 && action_tag == 1,
                    "{class_tag}/{action_tag}"
                );
                assert_eq!(
                    plan.rate_limited,
                    class_tag == 2 && action_tag == 2,
                    "{class_tag}/{action_tag}"
                );
                assert_eq!(
                    plan.overloaded,
                    action_tag == 2 && matches!(class_tag, 4 | 5)
                        || class_tag == 3 && action_tag == 1,
                    "{class_tag}/{action_tag}"
                );
            }
        }
        for class_tag in [-1, 6] {
            assert_eq!(failure_flags(class_tag, 1), Err(KernelError::InvalidInput));
        }
        assert_eq!(failure_flags(1, 3), Err(KernelError::InvalidInput));
    }

    #[test]
    fn sse_data_payload_exact_bom_join_and_unicode_cases() {
        for (input, expected) in [
            (vec!["{}".to_owned()], "{}"),
            (vec!["".to_owned()], ""),
            (vec!["\u{feff}\u{feff}{\"x\":1}".to_owned()], "{\"x\":1}"),
            (vec!["\u{feff}".to_owned(), "next".to_owned()], "\nnext"),
            (
                vec!["a".to_owned(), "".to_owned(), "b".to_owned()],
                "a\n\nb",
            ),
            (
                vec!["".to_owned(), "\u{feff}next".to_owned()],
                "\n\u{feff}next",
            ),
            (
                vec!["東京🧭".to_owned(), "line2".to_owned()],
                "東京🧭\nline2",
            ),
        ] {
            assert_eq!(payload_text(&input).unwrap(), expected);
        }
        assert_eq!(payload_text(&[]), Err(KernelError::InvalidInput));
        let lines = vec!["x".to_owned(); 600];
        assert_eq!(payload_text(&lines).unwrap(), lines.join("\n"));
    }

    #[test]
    fn chunk_scanner_returns_bounded_sorted_offsets_across_batches() {
        assert_eq!(newline_plan(b""), Err(KernelError::InvalidInput));
        let body = vec![b'\n'; 600];
        let first = newline_plan(&body).unwrap();
        assert_eq!(first.consumed, 256);
        assert_eq!(first.newlines, (0..256).collect::<Vec<_>>());
        let second = newline_plan(&body[256..]).unwrap();
        assert_eq!(second.consumed, 256);
        assert_eq!(second.newlines, (0..256).collect::<Vec<_>>());
        let last = newline_plan(&body[512..]).unwrap();
        assert_eq!(last.consumed, 88);
        assert_eq!(last.newlines, (0..88).collect::<Vec<_>>());
        assert_eq!(
            newline_plan(b"unterminated"),
            Ok(SseChunkLinePlan {
                newlines: vec![],
                consumed: "unterminated".len(),
            })
        );
        assert_eq!(
            newline_plan(b"\r\ndata:x\n"),
            Ok(SseChunkLinePlan {
                newlines: vec![1, 8],
                consumed: 9,
            })
        );
    }
}

#[cfg(test)]
mod sse_event_state_tests {
    use super::*;

    #[test]
    fn sse_event_state_selects_only_valid_buffer_transitions() {
        let empty = Vec::<String>::new();
        let present = vec!["first line".to_string(), "second line".to_string()];
        let poisoned = vec!["\0prodex-invalid-sse-data".to_string()];
        let almost = vec!["\0prodex-invalid-sse-data-extra".to_string()];
        let empty_first = vec![String::new(), "next".to_string()];
        for (data, expected) in [
            (&empty, SseEventStateAction::Empty),
            (&present, SseEventStateAction::Emit),
            (&poisoned, SseEventStateAction::Discard),
            (&almost, SseEventStateAction::Emit),
            (&empty_first, SseEventStateAction::Emit),
        ] {
            for operation in [
                SseEventStateOperation::Emit,
                SseEventStateOperation::ParsePayload,
            ] {
                assert_eq!(sse_event_state_action(data, operation, true), Ok(expected));
            }
        }
        assert_eq!(
            sse_event_state_action(&empty, SseEventStateOperation::IncomingData, true),
            Ok(SseEventStateAction::AppendIncoming),
        );
        assert_eq!(
            sse_event_state_action(&present, SseEventStateOperation::IncomingData, true),
            Ok(SseEventStateAction::AppendIncoming),
        );
        assert_eq!(
            sse_event_state_action(&poisoned, SseEventStateOperation::IncomingData, true),
            Ok(SseEventStateAction::IgnoreIncoming),
        );
        assert_eq!(
            sse_event_state_action(&poisoned, SseEventStateOperation::IncomingData, false),
            Ok(SseEventStateAction::MarkInvalid),
        );
        assert_eq!(
            sse_event_state_action(&present, SseEventStateOperation::IncomingData, false),
            Ok(SseEventStateAction::MarkInvalid),
        );
    }
}

#[cfg(test)]
mod sse_response_id_order_tests {
    use super::*;

    #[test]
    fn sse_response_id_order_deduplicates_unicode_in_bytewise_order() {
        let ids = [
            "resp-雪",
            "resp-b",
            "resp-é",
            "",
            "resp-a",
            "resp-b",
            "resp-🦀",
            "resp-a",
            "resp-é",
            "resp-雪",
            "resp-aa",
        ];
        let selected = response_id_sort_unique(&ids).unwrap();
        assert_eq!(
            selected
                .into_iter()
                .map(|index| ids[index])
                .collect::<Vec<_>>(),
            [
                "",
                "resp-a",
                "resp-aa",
                "resp-b",
                "resp-é",
                "resp-雪",
                "resp-🦀"
            ],
        );
        assert_eq!(response_id_sort_unique(&[]), Ok(vec![]));
        assert_eq!(response_id_sort_unique(&["", "", ""]), Ok(vec![0]));
        let descending = (0..1025)
            .rev()
            .map(|index| format!("response-{index:04}"))
            .collect::<Vec<_>>();
        let borrowed = descending.iter().map(String::as_str).collect::<Vec<_>>();
        let sorted = response_id_sort_unique(&borrowed)
            .unwrap()
            .into_iter()
            .map(|index| borrowed[index])
            .collect::<Vec<_>>();
        assert_eq!(sorted.len(), 1025);
        assert_eq!(sorted[0], "response-0000");
        assert_eq!(sorted[1024], "response-1024");
        assert!(sorted.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
