#![cfg(feature = "mojo-runtime")]

use prodex_mojo_core::runtime::{
    RuntimeProfileRouteCircuitAction, RuntimeProfileRouteCircuitActionInput,
    runtime_profile_route_circuit_action,
};

#[test]
fn route_circuit_admission_preserves_action_precedence() {
    use RuntimeProfileRouteCircuitAction::*;

    for (circuit_present, circuit_open, health_score_zero, expected) in [
        (false, false, false, AllowNoCircuit),
        (false, false, true, AllowNoCircuit),
        (false, true, false, AllowNoCircuit),
        (false, true, true, AllowNoCircuit),
        (true, true, false, RejectOpen),
        (true, true, true, RejectOpen),
        (true, false, true, ClearAndAllow),
        (true, false, false, ReserveAndAllow),
    ] {
        let input = RuntimeProfileRouteCircuitActionInput {
            circuit_present,
            circuit_open,
            health_score_zero,
        };
        assert_eq!(runtime_profile_route_circuit_action(input), Ok(expected));
    }
}
