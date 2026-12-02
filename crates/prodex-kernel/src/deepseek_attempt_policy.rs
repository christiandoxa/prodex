//! DeepSeek pre-commit attempt precedence.

use crate::KernelError;

/// The phase of the bounded DeepSeek attempt decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum DeepSeekAttemptKind {
    NativeFirstEvent = 0,
    Error = 1,
}

/// Bounded facts supplied to the DeepSeek pre-commit attempt planner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeepSeekAttemptInput {
    pub kind: DeepSeekAttemptKind,
    pub attempted_first_event_retries: u8,
    pub first_event_committed: bool,
    pub model_index: usize,
    pub model_count: usize,
    pub credential_index: usize,
    pub credential_count: usize,
    pub model_retry_allowed: bool,
    pub credential_retry_allowed: bool,
}

/// The effect selected before any model output is committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeepSeekAttemptAction {
    Return,
    NextModel,
    NextCredential,
}

/// Decide whether the one allowed native first-event retry remains available.
pub fn first_event_retry_allowed(
    attempted_retries: u8,
    first_event_committed: bool,
) -> Result<bool, KernelError> {
    Ok(attempted_retries == 0 && !first_event_committed)
}

/// Select model-before-credential recovery precedence from bounded attempt facts.
pub fn attempt_action(input: DeepSeekAttemptInput) -> Result<DeepSeekAttemptAction, KernelError> {
    if input.model_count > i64::MAX as usize
        || input.credential_count > i64::MAX as usize
        || input.model_index >= input.model_count
        || input.credential_index >= input.credential_count
    {
        return Err(KernelError::InvalidInput);
    }

    use DeepSeekAttemptAction::*;
    if input.kind == DeepSeekAttemptKind::NativeFirstEvent
        && !first_event_retry_allowed(
            input.attempted_first_event_retries,
            input.first_event_committed,
        )?
    {
        return Ok(Return);
    }
    if input.model_retry_allowed && input.model_index + 1 < input.model_count {
        Ok(NextModel)
    } else if input.credential_retry_allowed && input.credential_index + 1 < input.credential_count
    {
        Ok(NextCredential)
    } else {
        Ok(Return)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_event_budget_is_single_use_and_precommit_only() {
        assert!(first_event_retry_allowed(0, false).unwrap());
        assert!(!first_event_retry_allowed(1, false).unwrap());
        assert!(!first_event_retry_allowed(0, true).unwrap());
    }

    #[test]
    fn native_first_event_prefers_model_then_credential() {
        assert_eq!(
            attempt_action(DeepSeekAttemptInput {
                kind: DeepSeekAttemptKind::NativeFirstEvent,
                attempted_first_event_retries: 0,
                first_event_committed: false,
                model_index: 0,
                model_count: 2,
                credential_index: 0,
                credential_count: 2,
                model_retry_allowed: true,
                credential_retry_allowed: true,
            },)
            .unwrap(),
            DeepSeekAttemptAction::NextModel
        );
        assert_eq!(
            attempt_action(DeepSeekAttemptInput {
                kind: DeepSeekAttemptKind::NativeFirstEvent,
                attempted_first_event_retries: 0,
                first_event_committed: false,
                model_index: 1,
                model_count: 2,
                credential_index: 0,
                credential_count: 2,
                model_retry_allowed: true,
                credential_retry_allowed: true,
            },)
            .unwrap(),
            DeepSeekAttemptAction::NextCredential
        );
        assert_eq!(
            attempt_action(DeepSeekAttemptInput {
                kind: DeepSeekAttemptKind::NativeFirstEvent,
                attempted_first_event_retries: 1,
                first_event_committed: false,
                model_index: 0,
                model_count: 2,
                credential_index: 0,
                credential_count: 2,
                model_retry_allowed: true,
                credential_retry_allowed: true,
            },)
            .unwrap(),
            DeepSeekAttemptAction::Return
        );
    }

    #[test]
    fn error_attempts_do_not_consume_first_event_budget() {
        assert_eq!(
            attempt_action(DeepSeekAttemptInput {
                kind: DeepSeekAttemptKind::Error,
                attempted_first_event_retries: 1,
                first_event_committed: false,
                model_index: 0,
                model_count: 2,
                credential_index: 0,
                credential_count: 2,
                model_retry_allowed: true,
                credential_retry_allowed: true,
            })
            .unwrap(),
            DeepSeekAttemptAction::NextModel
        );
        assert_eq!(
            attempt_action(DeepSeekAttemptInput {
                kind: DeepSeekAttemptKind::Error,
                attempted_first_event_retries: 0,
                first_event_committed: true,
                model_index: 1,
                model_count: 2,
                credential_index: 1,
                credential_count: 2,
                model_retry_allowed: true,
                credential_retry_allowed: true,
            })
            .unwrap(),
            DeepSeekAttemptAction::Return
        );
    }

    #[test]
    fn invalid_attempt_shape_fails_closed() {
        let input = DeepSeekAttemptInput {
            kind: DeepSeekAttemptKind::NativeFirstEvent,
            attempted_first_event_retries: 0,
            first_event_committed: false,
            model_index: 0,
            model_count: 1,
            credential_index: 0,
            credential_count: 1,
            model_retry_allowed: true,
            credential_retry_allowed: true,
        };
        for invalid in [
            DeepSeekAttemptInput {
                model_index: 1,
                ..input
            },
            DeepSeekAttemptInput {
                model_count: 0,
                ..input
            },
            DeepSeekAttemptInput {
                credential_index: 1,
                ..input
            },
            DeepSeekAttemptInput {
                credential_count: 0,
                ..input
            },
        ] {
            assert_eq!(attempt_action(invalid), Err(KernelError::InvalidInput));
        }
    }
}
