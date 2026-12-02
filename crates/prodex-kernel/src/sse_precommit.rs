//! Limits for waiting on a commit-ready SSE event.

use crate::KernelError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SsePrecommitBoundary {
    Wait,
    DeadlineExceeded,
    ByteLimitExceeded,
    IncompleteEof,
}

/// Called only before a commit-ready event; it can wait or fail, never commit.
pub fn held_boundary(
    buffered_bytes: usize,
    byte_limit: usize,
    elapsed_ms: u64,
    deadline_ms: u64,
    upstream_eof: bool,
) -> Result<SsePrecommitBoundary, KernelError> {
    if byte_limit == 0 || deadline_ms == 0 {
        return Err(KernelError::InvalidInput);
    }
    Ok(if upstream_eof {
        SsePrecommitBoundary::IncompleteEof
    } else if buffered_bytes >= byte_limit {
        SsePrecommitBoundary::ByteLimitExceeded
    } else if elapsed_ms >= deadline_ms {
        SsePrecommitBoundary::DeadlineExceeded
    } else {
        SsePrecommitBoundary::Wait
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_sse_boundaries_never_authorize_commit() {
        assert_eq!(
            held_boundary(0, 100, 1_001, 300_000, false),
            Ok(SsePrecommitBoundary::Wait)
        );
        assert_eq!(
            held_boundary(99, 100, 299_999, 300_000, false),
            Ok(SsePrecommitBoundary::Wait)
        );
        assert_eq!(
            held_boundary(0, 100, 300_000, 300_000, false),
            Ok(SsePrecommitBoundary::DeadlineExceeded)
        );
        assert_eq!(
            held_boundary(100, 100, 0, 300_000, false),
            Ok(SsePrecommitBoundary::ByteLimitExceeded)
        );
        assert_eq!(
            held_boundary(1, 100, 0, 300_000, true),
            Ok(SsePrecommitBoundary::IncompleteEof)
        );
        assert_eq!(
            held_boundary(0, 100, 0, 300_000, true),
            Ok(SsePrecommitBoundary::IncompleteEof)
        );
        assert_eq!(
            held_boundary(0, 0, 0, 1, false),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            held_boundary(0, 1, 0, 0, false),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            held_boundary(100, 100, 300_000, 300_000, true),
            Ok(SsePrecommitBoundary::IncompleteEof)
        );
        assert_eq!(
            held_boundary(100, 100, 300_000, 300_000, false),
            Ok(SsePrecommitBoundary::ByteLimitExceeded)
        );
    }
}
