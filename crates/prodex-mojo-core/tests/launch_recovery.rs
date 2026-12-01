#![cfg(feature = "mojo-runtime")]

use prodex_mojo_core::launch::runtime_exit_status_cancelled;

#[test]
fn exit_status_policy_preserves_recovery_cancellation_matrix() {
    for (facts, expected) in [
        ((130, -1, -1, -1), true),
        ((1, 2, 2, -1), true),
        ((1, 2, 15, -1), false),
        ((99, -1, -1, 99), true),
        ((99, -1, -1, 100), false),
    ] {
        assert_eq!(
            runtime_exit_status_cancelled(facts.0, facts.1, facts.2, facts.3),
            Ok(expected)
        );
    }
}
