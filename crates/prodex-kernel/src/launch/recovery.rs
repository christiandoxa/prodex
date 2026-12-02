//! Single semantic owner for live native recovery arbitration.
use crate::KernelError;

#[path = "recovery/native_wire.rs"]
mod native_wire;
pub use native_wire::{NativeRecoveryWireInput, in_place_recovery_action_from_wire};

#[repr(i64)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryObservationKind {
    Other = 0,
    Activity = 1,
    Terminal = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryObservationAction {
    Ignore,
    Clear,
    Arm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeGoalStatus {
    Absent,
    Active,
    Blocked,
    UsageLimited,
    Paused,
    BudgetLimited,
    Complete,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeThreadStatus {
    Unknown,
    Idle,
    SystemError,
    Active,
    NotLoaded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InPlaceRecoveryAction {
    Defer,
    Stop,
    ResumeGoal,
    ContinueTurn,
}

/// Keep the cursor for repeated hooks and retain the canonical root session.
pub fn session_marker_should_update(
    canonical_session: bool,
    existing_marker: bool,
    same_session: bool,
) -> Result<bool, KernelError> {
    if same_session && !existing_marker {
        return Err(KernelError::InvalidInput);
    }
    Ok(!existing_marker || (canonical_session && !same_session))
}

/// Exit codes are sign-extended i32 values, including Windows NTSTATUS.
/// A control-C exit code of -1 denotes a host without Windows status.
pub fn runtime_exit_status_cancelled(
    exit_code: i64,
    signal: i64,
    interrupt_signal: i64,
    control_c_exit_code: i64,
) -> Result<bool, KernelError> {
    let windows_status = control_c_exit_code != -1;
    if i32::try_from(exit_code).is_err()
        || i32::try_from(control_c_exit_code).is_err()
        || (!windows_status && exit_code < -1)
        || signal < -1
        || interrupt_signal < -1
    {
        return Err(KernelError::InvalidInput);
    }
    Ok(exit_code == 130
        || (interrupt_signal >= 0 && signal == interrupt_signal)
        || (windows_status && exit_code == control_c_exit_code))
}

/// Bounded no-progress retry delay. The host applies it after observing a new
/// failed turn; elapsed upstream timeout time must not consume this delay.
pub const fn recovery_retry_delay_ms(attempts_without_progress: u32) -> u64 {
    match attempts_without_progress {
        0 => 0,
        1 => 5_000,
        2 => 10_000,
        3 => 20_000,
        4 => 40_000,
        _ => 60_000,
    }
}

pub const fn recovery_observation_action(
    kind: RecoveryObservationKind,
    session_matches: bool,
    recoverable: bool,
) -> RecoveryObservationAction {
    use RecoveryObservationAction as Action;
    if !session_matches {
        return Action::Ignore;
    }
    match kind {
        RecoveryObservationKind::Other => Action::Ignore,
        RecoveryObservationKind::Terminal if recoverable => Action::Arm,
        RecoveryObservationKind::Activity | RecoveryObservationKind::Terminal => Action::Clear,
    }
}

pub const fn in_place_recovery_action(
    verified: bool,
    thread_status: NativeThreadStatus,
    expected_goal: bool,
    goal_status: NativeGoalStatus,
    budget_available: bool,
) -> InPlaceRecoveryAction {
    use InPlaceRecoveryAction as Action;
    use NativeGoalStatus as Goal;
    // Codex reports running work and pending approvals or input as Active.
    if !verified
        || !matches!(
            thread_status,
            NativeThreadStatus::Idle | NativeThreadStatus::SystemError
        )
    {
        return Action::Defer;
    }
    match goal_status {
        Goal::Absent if !expected_goal => Action::ContinueTurn,
        Goal::Active | Goal::Blocked | Goal::UsageLimited if budget_available => Action::ResumeGoal,
        Goal::Absent
        | Goal::Active
        | Goal::Blocked
        | Goal::UsageLimited
        | Goal::Paused
        | Goal::BudgetLimited
        | Goal::Complete
        | Goal::Unknown => Action::Stop,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn session_marker_policy_protects_root_owner_and_unread_error_cursor() {
        use super::*;
        for canonical in [false, true] {
            assert_eq!(
                session_marker_should_update(canonical, false, false),
                Ok(true)
            );
            assert_eq!(
                session_marker_should_update(canonical, true, true),
                Ok(false)
            );
        }
        assert_eq!(session_marker_should_update(false, true, false), Ok(false));
        assert_eq!(session_marker_should_update(true, true, false), Ok(true));
        assert_eq!(
            session_marker_should_update(true, false, true),
            Err(KernelError::InvalidInput)
        );
    }

    #[test]
    fn exit_status_cancellation_keeps_platform_facts_at_the_boundary() {
        assert!(runtime_exit_status_cancelled(130, -1, -1, -1).unwrap());
        assert!(runtime_exit_status_cancelled(-1, 2, 2, -1).unwrap());
        assert!(runtime_exit_status_cancelled(99, -1, -1, 99).unwrap());
        assert!(!runtime_exit_status_cancelled(1, -1, 2, -1).unwrap());
        assert!(!runtime_exit_status_cancelled(1, -1, -1, 99).unwrap());
    }

    use super::*;

    #[test]
    fn recovery_observation_defers_intermediate_errors_and_ignores_other_sessions() {
        use RecoveryObservationAction::*;
        use RecoveryObservationKind::*;
        assert_eq!(recovery_observation_action(Other, true, true), Ignore);
        assert_eq!(recovery_observation_action(Terminal, false, true), Ignore);
        assert_eq!(recovery_observation_action(Terminal, true, true), Arm);
        assert_eq!(recovery_observation_action(Terminal, true, false), Clear);
        assert_eq!(recovery_observation_action(Activity, true, false), Clear);
    }

    #[test]
    fn in_place_recovery_never_overrides_pauses_budgets_completion_or_active_turns() {
        use InPlaceRecoveryAction::*;
        use NativeGoalStatus::*;
        for status in [Active, Blocked, UsageLimited] {
            assert_eq!(
                in_place_recovery_action(true, NativeThreadStatus::Idle, true, status, true),
                ResumeGoal
            );
            assert_eq!(
                in_place_recovery_action(true, NativeThreadStatus::Active, true, status, true),
                Defer
            );
            assert_eq!(
                in_place_recovery_action(false, NativeThreadStatus::Idle, true, status, true),
                Defer
            );
            assert_eq!(
                in_place_recovery_action(true, NativeThreadStatus::Idle, true, status, false),
                Stop
            );
        }
        for status in [Paused, BudgetLimited, Complete, Unknown] {
            assert_eq!(
                in_place_recovery_action(true, NativeThreadStatus::Idle, true, status, true),
                Stop
            );
        }
        assert_eq!(
            in_place_recovery_action(true, NativeThreadStatus::Idle, true, Absent, true),
            Stop
        );
        assert_eq!(
            in_place_recovery_action(true, NativeThreadStatus::Idle, false, Absent, true),
            ContinueTurn
        );
    }

    #[test]
    fn native_thread_recovery_recognizes_system_errors_without_interrupting_active_work() {
        for thread_status in [NativeThreadStatus::Idle, NativeThreadStatus::SystemError] {
            assert_eq!(
                in_place_recovery_action(
                    true,
                    thread_status,
                    true,
                    NativeGoalStatus::Blocked,
                    true
                ),
                InPlaceRecoveryAction::ResumeGoal
            );
            assert_eq!(
                in_place_recovery_action(
                    true,
                    thread_status,
                    false,
                    NativeGoalStatus::Absent,
                    true
                ),
                InPlaceRecoveryAction::ContinueTurn
            );
            for stopped_goal in [
                NativeGoalStatus::Paused,
                NativeGoalStatus::BudgetLimited,
                NativeGoalStatus::Complete,
            ] {
                assert_eq!(
                    in_place_recovery_action(true, thread_status, true, stopped_goal, true),
                    InPlaceRecoveryAction::Stop
                );
            }
        }
        for thread_status in [
            NativeThreadStatus::Active,
            NativeThreadStatus::NotLoaded,
            NativeThreadStatus::Unknown,
        ] {
            assert_eq!(
                in_place_recovery_action(
                    true,
                    thread_status,
                    true,
                    NativeGoalStatus::Blocked,
                    true
                ),
                InPlaceRecoveryAction::Defer
            );
        }
    }
}

#[cfg(test)]
#[path = "recovery_exit_status_tests.rs"]
mod recovery_exit_status_tests;

#[cfg(test)]
mod retry_delay_tests {
    use super::*;

    #[test]
    fn native_recovery_backoff_is_bounded_and_does_not_overflow() {
        for (attempts, delay) in [
            (0, 0),
            (1, 5_000),
            (2, 10_000),
            (3, 20_000),
            (4, 40_000),
            (5, 60_000),
            (6, 60_000),
            (u32::MAX, 60_000),
        ] {
            assert_eq!(recovery_retry_delay_ms(attempts), delay);
        }
    }
}
