use crate::KernelError;

fn valid_release_epoch(epoch: Option<i64>) -> bool {
    epoch.is_none_or(|epoch| epoch >= 0)
}

/// Merge release timestamps without moving the session's release fence backward.
pub fn merge_session_release_epoch(
    left: Option<i64>,
    right: Option<i64>,
) -> Result<Option<i64>, KernelError> {
    if !valid_release_epoch(left) || !valid_release_epoch(right) {
        return Err(KernelError::InvalidInput);
    }
    Ok(left.max(right))
}

/// Legacy bindings can predate the Unix epoch. Release timestamps are nonnegative.
pub fn session_binding_survives_release(
    bound_at: i64,
    released_at: Option<i64>,
) -> Result<bool, KernelError> {
    if !valid_release_epoch(released_at) {
        return Err(KernelError::InvalidInput);
    }
    Ok(released_at.is_none_or(|released_at| bound_at > released_at))
}

/// Choose a rebinding timestamp strictly after any recorded release.
pub fn session_binding_epoch(now: i64, released_at: Option<i64>) -> Result<i64, KernelError> {
    if now < 0 || !valid_release_epoch(released_at) {
        return Err(KernelError::InvalidInput);
    }
    let Some(released_at) = released_at else {
        return Ok(now);
    };
    let next_epoch = released_at
        .checked_add(1)
        .ok_or(KernelError::InvalidInput)?;
    Ok(now.max(next_epoch))
}

/// A self-contained request can reset a stale session conflict before commit.
pub fn session_full_history_reset_allowed(
    previous_response: bool,
    turn_state: bool,
    full_history: bool,
    conflict: bool,
    committed: bool,
) -> Result<bool, KernelError> {
    Ok(!previous_response && !turn_state && full_history && conflict && !committed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_epoch_preserves_release_across_rebind_and_rejects_stale_owner() {
        assert_eq!(merge_session_release_epoch(None, None), Ok(None));
        assert_eq!(merge_session_release_epoch(None, Some(110)), Ok(Some(110)));
        assert_eq!(
            merge_session_release_epoch(Some(110), Some(100)),
            Ok(Some(110))
        );
        assert_eq!(session_binding_survives_release(110, Some(110)), Ok(false));
        assert_eq!(session_binding_survives_release(109, Some(110)), Ok(false));
        assert_eq!(session_binding_survives_release(111, Some(110)), Ok(true));
        assert_eq!(session_binding_survives_release(-10, None), Ok(true));
        assert_eq!(session_binding_survives_release(-10, Some(110)), Ok(false));
        assert_eq!(session_binding_epoch(110, Some(110)), Ok(111));
        assert_eq!(session_binding_epoch(112, Some(110)), Ok(112));
    }

    #[test]
    fn session_epoch_rejects_negative_releases_and_an_unrepresentable_rebind() {
        assert_eq!(
            merge_session_release_epoch(Some(-1), Some(110)),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            session_binding_survives_release(110, Some(-1)),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            session_binding_epoch(-1, None),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(session_binding_epoch(112, Some(i64::MAX - 1)), Ok(i64::MAX));
        assert_eq!(
            session_binding_epoch(112, Some(i64::MAX)),
            Err(KernelError::InvalidInput)
        );
    }

    #[test]
    fn full_history_session_reset_never_weakens_committed_or_opaque_continuations() {
        for previous in [false, true] {
            for turn in [false, true] {
                for history in [false, true] {
                    for conflict in [false, true] {
                        for committed in [false, true] {
                            assert_eq!(
                                session_full_history_reset_allowed(
                                    previous, turn, history, conflict, committed
                                ),
                                Ok(!previous && !turn && history && conflict && !committed)
                            );
                        }
                    }
                }
            }
        }
    }
}
