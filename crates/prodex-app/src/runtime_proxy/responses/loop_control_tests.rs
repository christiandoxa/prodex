use super::*;

fn loop_input(phase: ResponsesLoopPhase) -> ResponsesLoopInput {
    ResponsesLoopInput {
        phase,
        budget_exhausted: false,
        hard_affinity: false,
        compact_followup: false,
        transient_recovery_pending: false,
        inflight_relief_pending: false,
        cold_start_pending: false,
        direct_fallback_allowed: false,
        stream_committed: false,
    }
}

#[test]
fn loop_golden_cases_keep_precedence_and_commit_boundary() {
    let mut input = loop_input(ResponsesLoopPhase::BudgetExhausted);
    assert_eq!(responses_loop_action(input), ResponsesLoopAction::Attempt);

    input.budget_exhausted = true;
    input.compact_followup = true;
    input.transient_recovery_pending = true;
    input.direct_fallback_allowed = true;
    assert_eq!(
        responses_loop_action(input),
        ResponsesLoopAction::ReturnCompactFailure
    );

    input.compact_followup = false;
    assert_eq!(
        responses_loop_action(input),
        ResponsesLoopAction::WaitTransientRecovery
    );
    input.hard_affinity = true;
    assert_eq!(
        responses_loop_action(input),
        ResponsesLoopAction::ReturnFinalFailure
    );

    input = loop_input(ResponsesLoopPhase::CandidateExhausted);
    input.inflight_relief_pending = true;
    input.compact_followup = true;
    input.cold_start_pending = true;
    input.direct_fallback_allowed = true;
    assert_eq!(
        responses_loop_action(input),
        ResponsesLoopAction::WaitInflightRelief
    );
    input.inflight_relief_pending = false;
    assert_eq!(
        responses_loop_action(input),
        ResponsesLoopAction::ReturnCompactFailure
    );
    input.compact_followup = false;
    assert_eq!(
        responses_loop_action(input),
        ResponsesLoopAction::WaitColdStart
    );
    input.cold_start_pending = false;
    assert_eq!(
        responses_loop_action(input),
        ResponsesLoopAction::DirectFallback
    );
    input.stream_committed = true;
    assert_eq!(
        responses_loop_action(input),
        ResponsesLoopAction::ReturnWithoutRotation
    );
}
