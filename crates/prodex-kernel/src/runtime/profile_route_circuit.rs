use crate::KernelError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeProfileRouteCircuitActionInput {
    pub circuit_present: bool,
    pub circuit_open: bool,
    pub health_score_zero: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeProfileRouteCircuitAction {
    AllowNoCircuit,
    RejectOpen,
    ClearAndAllow,
    ReserveAndAllow,
}

/// Plans route-circuit admission from facts gathered under the runtime lock.
pub fn runtime_profile_route_circuit_action(
    input: RuntimeProfileRouteCircuitActionInput,
) -> Result<RuntimeProfileRouteCircuitAction, KernelError> {
    use RuntimeProfileRouteCircuitAction::*;
    Ok(
        match (
            input.circuit_present,
            input.circuit_open,
            input.health_score_zero,
        ) {
            (false, _, _) => AllowNoCircuit,
            (true, true, _) => RejectOpen,
            (true, false, true) => ClearAndAllow,
            (true, false, false) => ReserveAndAllow,
        },
    )
}
