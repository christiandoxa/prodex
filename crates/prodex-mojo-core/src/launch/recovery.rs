//! Single semantic owner for live native recovery arbitration.
use crate::MojoError;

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

#[repr(i64)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeGoalStatus {
    Absent = 0,
    Active = 1,
    Blocked = 2,
    UsageLimited = 3,
    Paused = 4,
    BudgetLimited = 5,
    Complete = 6,
    Unknown = 7,
}

#[repr(i64)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeThreadStatus {
    Unknown = 0,
    Idle = 1,
    SystemError = 2,
    Active = 3,
    NotLoaded = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InPlaceRecoveryAction {
    Defer,
    Stop,
    ResumeGoal,
    ContinueTurn,
}

unsafe extern "C" {
    fn prodex_launch_in_place_recovery_v2(
        abi: i64,
        verified: i64,
        thread_status: i64,
        expected_goal: i64,
        goal_status: i64,
        budget_available: i64,
    ) -> i64;

}

/// Keep the cursor for repeated hooks and retain the canonical root session.
pub fn session_marker_should_update(
    canonical_session: bool,
    existing_marker: bool,
    same_session: bool,
) -> Result<bool, MojoError> {
    if same_session && !existing_marker {
        return Err(MojoError::InvalidInput);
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
) -> Result<bool, MojoError> {
    let windows_status = control_c_exit_code != -1;
    if i32::try_from(exit_code).is_err()
        || i32::try_from(control_c_exit_code).is_err()
        || (!windows_status && exit_code < -1)
        || signal < -1
        || interrupt_signal < -1
    {
        return Err(MojoError::InvalidInput);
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

pub fn in_place_recovery_action(
    verified: bool,
    thread_status: NativeThreadStatus,
    expected_goal: bool,
    goal_status: NativeGoalStatus,
    budget_available: bool,
) -> Result<InPlaceRecoveryAction, MojoError> {
    decode_in_place_recovery_action(unsafe {
        prodex_launch_in_place_recovery_v2(
            2,
            i64::from(verified),
            thread_status as i64,
            i64::from(expected_goal),
            goal_status as i64,
            i64::from(budget_available),
        )
    })
}

fn decode_in_place_recovery_action(result: i64) -> Result<InPlaceRecoveryAction, MojoError> {
    match result {
        0 => Ok(InPlaceRecoveryAction::Defer),
        1 => Ok(InPlaceRecoveryAction::Stop),
        2 => Ok(InPlaceRecoveryAction::ResumeGoal),
        3 => Ok(InPlaceRecoveryAction::ContinueTurn),
        -3 => Err(MojoError::AbiMismatch),
        -2 => Err(MojoError::InvalidInput),
        _ => Err(MojoError::InvalidOutput),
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
            Err(MojoError::InvalidInput)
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
                Ok(ResumeGoal)
            );
            assert_eq!(
                in_place_recovery_action(true, NativeThreadStatus::Active, true, status, true),
                Ok(Defer)
            );
            assert_eq!(
                in_place_recovery_action(false, NativeThreadStatus::Idle, true, status, true),
                Ok(Defer)
            );
            assert_eq!(
                in_place_recovery_action(true, NativeThreadStatus::Idle, true, status, false),
                Ok(Stop)
            );
        }
        for status in [Paused, BudgetLimited, Complete, Unknown] {
            assert_eq!(
                in_place_recovery_action(true, NativeThreadStatus::Idle, true, status, true),
                Ok(Stop)
            );
        }
        assert_eq!(
            in_place_recovery_action(true, NativeThreadStatus::Idle, true, Absent, true),
            Ok(Stop)
        );
        assert_eq!(
            in_place_recovery_action(true, NativeThreadStatus::Idle, false, Absent, true),
            Ok(ContinueTurn)
        );
        assert_eq!(
            unsafe { prodex_launch_in_place_recovery_v2(1, 1, 1, 1, 1, 1) },
            -3
        );
        assert_eq!(
            unsafe { prodex_launch_in_place_recovery_v2(2, 2, 1, 1, 1, 1) },
            -2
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
                Ok(InPlaceRecoveryAction::ResumeGoal)
            );
            assert_eq!(
                in_place_recovery_action(
                    true,
                    thread_status,
                    false,
                    NativeGoalStatus::Absent,
                    true
                ),
                Ok(InPlaceRecoveryAction::ContinueTurn)
            );
            for stopped_goal in [
                NativeGoalStatus::Paused,
                NativeGoalStatus::BudgetLimited,
                NativeGoalStatus::Complete,
            ] {
                assert_eq!(
                    in_place_recovery_action(true, thread_status, true, stopped_goal, true),
                    Ok(InPlaceRecoveryAction::Stop)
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
                Ok(InPlaceRecoveryAction::Defer)
            );
        }
        assert_eq!(
            unsafe { prodex_launch_in_place_recovery_v2(2, 1, 5, 1, 2, 1) },
            -2
        );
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
