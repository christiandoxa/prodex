//! Gemini finish-reason retry and conversation history decisions.

#[cfg(feature = "mojo-provider-constraints")]
use crate::MojoError;

pub(crate) fn retryable_finish_reason(reason: &str) -> bool {
    matches!(
        reason,
        "MALFORMED_FUNCTION_CALL" | "UNEXPECTED_TOOL_CALL" | "OTHER"
    )
}

#[cfg(feature = "mojo-provider-constraints")]
#[repr(i64)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GeminiFailureOperation {
    RetryableFinishReason = 1,
    TerminalWithoutHistory = 2,
}

#[cfg(feature = "mojo-provider-constraints")]
pub fn gemini_failure_policy(
    operation: GeminiFailureOperation,
    status_or_reason: Option<&str>,
    has_error: bool,
) -> Result<bool, MojoError> {
    Ok(match operation {
        GeminiFailureOperation::RetryableFinishReason => {
            status_or_reason.is_some_and(retryable_finish_reason)
        }
        GeminiFailureOperation::TerminalWithoutHistory => {
            has_error || matches!(status_or_reason, Some("failed" | "incomplete"))
        }
    })
}
