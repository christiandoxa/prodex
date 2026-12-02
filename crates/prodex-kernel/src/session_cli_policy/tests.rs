use super::*;

#[test]
fn resume_policy_keeps_repair_precedence() {
    assert_eq!(
        resume_repair_action(false, false, false),
        Ok(SessionResumeRepairAction::InspectUnrepairable),
    );
    assert_eq!(
        resume_repair_action(false, true, true),
        Ok(SessionResumeRepairAction::Reject),
    );
    assert_eq!(
        resume_repair_action(true, false, true),
        Ok(SessionResumeRepairAction::Continue),
    );
}

#[test]
fn prompt_write_queue_plan_preserves_retry_and_verification_states() {
    assert_eq!(
        prompt_write_queue_plan(0, false).unwrap(),
        SessionPromptWriteQueuePlan {
            retry: true,
            action: SessionPromptWriteQueueAction::QueueFailed,
        }
    );
    assert_eq!(
        prompt_write_queue_plan(2, true).unwrap(),
        SessionPromptWriteQueuePlan {
            retry: false,
            action: SessionPromptWriteQueueAction::PendingObserved,
        }
    );
    assert_eq!(
        prompt_write_queue_plan(2, false).unwrap(),
        SessionPromptWriteQueuePlan {
            retry: false,
            action: SessionPromptWriteQueueAction::AwaitRollout,
        }
    );
    assert_eq!(
        prompt_write_queue_plan(1, false).unwrap(),
        SessionPromptWriteQueuePlan {
            retry: true,
            action: SessionPromptWriteQueueAction::NotAddressable,
        }
    );
    assert_eq!(
        prompt_write_queue_plan(4, false),
        Err(KernelError::InvalidInput)
    );
}

#[test]
fn prompt_write_policy_covers_roles_resolution_and_line_bounds() {
    assert!(
        prompt_write_process_role_allowed(
            SessionPromptWriteProcessRole::PlainProdex,
            true,
            1,
            false,
            false,
        )
        .unwrap()
    );
    assert!(
        !prompt_write_process_role_allowed(
            SessionPromptWriteProcessRole::CodexWriter,
            true,
            3,
            false,
            false,
        )
        .unwrap()
    );
    assert_eq!(
        prompt_write_resolution_plan(true, true, false).unwrap(),
        SessionPromptWriteResolutionPlan {
            stale: true,
            no_session: false,
            retry: false,
        }
    );
    assert_eq!(
        prompt_write_output_line_plan(SessionPromptWriteOutputLineInput {
            raw_length: 70_000,
            read_limit: 64 * 1024,
            verify_limit: 512 * 1024,
            utf8_valid: true,
            json_valid: true,
            shape_valid: true,
            visible_user_message: true,
            limit_reached: false,
        })
        .unwrap(),
        SessionPromptWriteOutputLineAction::Process
    );
    assert_eq!(
        prompt_write_output_line_plan(SessionPromptWriteOutputLineInput {
            raw_length: 70_000,
            read_limit: 64 * 1024,
            verify_limit: 512 * 1024,
            utf8_valid: true,
            json_valid: true,
            shape_valid: true,
            visible_user_message: false,
            limit_reached: false,
        })
        .unwrap(),
        SessionPromptWriteOutputLineAction::Oversized
    );
    assert_eq!(
        prompt_write_output_line_plan(SessionPromptWriteOutputLineInput {
            raw_length: 4,
            read_limit: 64 * 1024,
            verify_limit: 512 * 1024,
            utf8_valid: true,
            json_valid: false,
            shape_valid: false,
            visible_user_message: false,
            limit_reached: false,
        })
        .unwrap(),
        SessionPromptWriteOutputLineAction::Malformed
    );
    assert_eq!(
        prompt_write_gap_text(2).unwrap(),
        "output gap: malformed_record; record omitted"
    );
    assert_eq!(
        prompt_write_endpoint_mode(true, true, false, false).unwrap(),
        1
    );
    assert_eq!(
        prompt_write_endpoint_mode(true, false, true, true).unwrap(),
        2
    );
    assert_eq!(
        prompt_write_endpoint_mode(false, true, false, false).unwrap(),
        0
    );
    for (action, expected) in [
        (
            SessionPromptWriteQueueAction::QueueFailed,
            SessionPromptWriteVerification::QueueFailed,
        ),
        (
            SessionPromptWriteQueueAction::NotAddressable,
            SessionPromptWriteVerification::NotAddressable,
        ),
        (
            SessionPromptWriteQueueAction::Ambiguous,
            SessionPromptWriteVerification::Ambiguous,
        ),
        (
            SessionPromptWriteQueueAction::PendingObserved,
            SessionPromptWriteVerification::PendingObserved,
        ),
        (
            SessionPromptWriteQueueAction::AwaitRollout,
            SessionPromptWriteVerification::AwaitRollout,
        ),
    ] {
        assert_eq!(prompt_write_verification_plan(action).unwrap(), expected);
    }
}

#[test]
fn prompt_write_policy_rejects_invalid_matrix_values() {
    assert_eq!(
        prompt_write_process_role_allowed(
            SessionPromptWriteProcessRole::PlainProdex,
            true,
            4,
            false,
            false,
        ),
        Err(KernelError::InvalidInput)
    );
    assert_eq!(prompt_write_gap_text(3), Err(KernelError::InvalidInput));
    assert_eq!(
        prompt_write_output_line_plan(SessionPromptWriteOutputLineInput {
            raw_length: 1,
            read_limit: 2,
            verify_limit: 3,
            utf8_valid: true,
            json_valid: true,
            shape_valid: true,
            visible_user_message: false,
            limit_reached: false,
        }),
        Ok(SessionPromptWriteOutputLineAction::Process)
    );
}

#[test]
fn writer_authorization_preserves_executable_command_and_safety_checks() {
    use SessionPromptWriteProcessRole::{CodexWriter, PlainProdex};
    for (role, executable, command, forbidden, remote, allowed) in [
        (PlainProdex, true, 1, false, false, true),
        (PlainProdex, true, 1, true, false, false),
        (PlainProdex, true, 0, false, false, false),
        (PlainProdex, false, 1, false, false, false),
        (CodexWriter, true, 0, false, false, true),
        (CodexWriter, true, 1, false, false, true),
        (CodexWriter, true, 2, false, false, true),
        (CodexWriter, true, 3, false, false, false),
        (CodexWriter, true, 2, false, true, false),
        (CodexWriter, false, 2, false, false, false),
    ] {
        assert_eq!(
            prompt_write_process_role_allowed(role, executable, command, forbidden, remote),
            Ok(allowed)
        );
    }
}
