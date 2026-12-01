#![forbid(unsafe_code)]
//! Minimal transport-neutral provider runtime primitives.

use prodex_provider_core::ProviderErrorClass;
pub use prodex_provider_core::RuntimeProviderBindingIdentity;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderStreamMode {
    Unary,
    Streaming,
}

#[repr(i64)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderRetryStage {
    BeforeDispatch = 0,
    BeforeFirstByte = 1,
    AfterFirstByte = 2,
    AfterCancellation = 3,
}

#[repr(i64)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderRetryCause {
    NextModel = 0,
    RotateCredential = 1,
    NextProvider = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderRetryDecision {
    Allowed,
    DeniedCommitted,
    DeniedBudgetExhausted,
    DeniedNotRetryable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProviderRetryPolicy {
    pub max_precommit_attempts: u8,
}

impl ProviderRetryPolicy {
    pub const fn single_retry() -> Self {
        Self {
            max_precommit_attempts: 1,
        }
    }

    pub const fn bounded(max_precommit_attempts: u8) -> Self {
        Self {
            max_precommit_attempts,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderRetryTransition {
    Terminal,
    NextModel,
    RotateCredential,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProviderRetryPlan {
    pub stage: ProviderRetryStage,
    pub decision: ProviderRetryDecision,
    pub attempted_precommit_retries: u8,
    pub remaining_precommit_retries: u8,
}

pub fn plan_provider_retry_transition(
    error_class: ProviderErrorClass,
    model_index: usize,
    model_count: usize,
    auth_index: usize,
    auth_count: usize,
    retry_enabled: bool,
) -> ProviderRetryTransition {
    if !retry_enabled {
        return ProviderRetryTransition::Terminal;
    }
    if retry_budget_allows(model_index, model_count)
        && retry_eligible(ProviderRetryCause::NextModel, error_class)
    {
        return ProviderRetryTransition::NextModel;
    }
    if retry_budget_allows(auth_index, auth_count)
        && retry_eligible(ProviderRetryCause::RotateCredential, error_class)
    {
        return ProviderRetryTransition::RotateCredential;
    }
    ProviderRetryTransition::Terminal
}

pub fn plan_provider_retry(
    policy: ProviderRetryPolicy,
    stage: ProviderRetryStage,
    cause: ProviderRetryCause,
    error_class: ProviderErrorClass,
    attempted_precommit_retries: u8,
) -> ProviderRetryPlan {
    let remaining_precommit_retries = policy
        .max_precommit_attempts
        .saturating_sub(attempted_precommit_retries);
    let decision = match stage {
        ProviderRetryStage::AfterFirstByte | ProviderRetryStage::AfterCancellation => {
            ProviderRetryDecision::DeniedCommitted
        }
        ProviderRetryStage::BeforeDispatch | ProviderRetryStage::BeforeFirstByte => {
            if !retry_eligible(cause, error_class) {
                ProviderRetryDecision::DeniedNotRetryable
            } else if remaining_precommit_retries == 0 {
                ProviderRetryDecision::DeniedBudgetExhausted
            } else {
                ProviderRetryDecision::Allowed
            }
        }
    };
    ProviderRetryPlan {
        stage,
        decision,
        attempted_precommit_retries,
        remaining_precommit_retries,
    }
}

fn retry_budget_allows(index: usize, choice_count: usize) -> bool {
    // A lane can retry at most 255 times after its initial attempt.
    index < choice_count.saturating_sub(1).min(usize::from(u8::MAX))
}

fn retry_eligible(cause: ProviderRetryCause, error_class: ProviderErrorClass) -> bool {
    match cause {
        ProviderRetryCause::NextModel => matches!(
            error_class,
            ProviderErrorClass::Quota
                | ProviderErrorClass::RateLimit
                | ProviderErrorClass::Transient
                | ProviderErrorClass::NotFound
        ),
        ProviderRetryCause::RotateCredential => matches!(
            error_class,
            ProviderErrorClass::Auth
                | ProviderErrorClass::Quota
                | ProviderErrorClass::RateLimit
                | ProviderErrorClass::Transient
        ),
        ProviderRetryCause::NextProvider => matches!(
            error_class,
            ProviderErrorClass::Quota
                | ProviderErrorClass::RateLimit
                | ProviderErrorClass::Transient
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_retry_matrix_preserves_stage_and_error_eligibility() {
        use ProviderErrorClass::{Auth, NotFound, Other, Quota, RateLimit, Transient};

        let stages = [
            ProviderRetryStage::BeforeDispatch,
            ProviderRetryStage::BeforeFirstByte,
            ProviderRetryStage::AfterFirstByte,
            ProviderRetryStage::AfterCancellation,
        ];
        let eligible_classes: [(ProviderRetryCause, &[ProviderErrorClass]); 3] = [
            (
                ProviderRetryCause::NextModel,
                &[Quota, RateLimit, Transient, NotFound],
            ),
            (
                ProviderRetryCause::RotateCredential,
                &[Auth, Quota, RateLimit, Transient],
            ),
            (
                ProviderRetryCause::NextProvider,
                &[Quota, RateLimit, Transient],
            ),
        ];
        for stage in stages {
            for (cause, eligible) in eligible_classes {
                for error_class in [Auth, Quota, RateLimit, Transient, NotFound, Other] {
                    let plan = plan_provider_retry(
                        ProviderRetryPolicy::bounded(2),
                        stage,
                        cause,
                        error_class,
                        1,
                    );
                    let decision = if matches!(
                        stage,
                        ProviderRetryStage::AfterFirstByte | ProviderRetryStage::AfterCancellation
                    ) {
                        ProviderRetryDecision::DeniedCommitted
                    } else if eligible.contains(&error_class) {
                        ProviderRetryDecision::Allowed
                    } else {
                        ProviderRetryDecision::DeniedNotRetryable
                    };
                    assert_eq!(
                        plan,
                        ProviderRetryPlan {
                            stage,
                            decision,
                            attempted_precommit_retries: 1,
                            remaining_precommit_retries: 1,
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn exhausted_budget_preserves_commitment_and_eligibility_precedence() {
        for (stage, error_class, decision) in [
            (
                ProviderRetryStage::AfterCancellation,
                ProviderErrorClass::Other,
                ProviderRetryDecision::DeniedCommitted,
            ),
            (
                ProviderRetryStage::BeforeFirstByte,
                ProviderErrorClass::Other,
                ProviderRetryDecision::DeniedNotRetryable,
            ),
            (
                ProviderRetryStage::BeforeFirstByte,
                ProviderErrorClass::Quota,
                ProviderRetryDecision::DeniedBudgetExhausted,
            ),
        ] {
            let plan = plan_provider_retry(
                ProviderRetryPolicy::single_retry(),
                stage,
                ProviderRetryCause::NextModel,
                error_class,
                2,
            );
            assert_eq!(plan.decision, decision);
            assert_eq!(plan.remaining_precommit_retries, 0);
        }
    }

    #[test]
    fn retry_transition_preserves_priority_and_disabled_retries() {
        assert_eq!(
            plan_provider_retry_transition(ProviderErrorClass::NotFound, 0, 2, 0, 2, true),
            ProviderRetryTransition::NextModel
        );
        assert_eq!(
            plan_provider_retry_transition(ProviderErrorClass::Auth, 1, 2, 0, 2, true),
            ProviderRetryTransition::RotateCredential
        );
        assert_eq!(
            plan_provider_retry_transition(ProviderErrorClass::Transient, 1, 2, 1, 2, true),
            ProviderRetryTransition::Terminal
        );
        assert_eq!(
            plan_provider_retry_transition(ProviderErrorClass::NotFound, 0, 2, 0, 2, false),
            ProviderRetryTransition::Terminal
        );
    }

    #[test]
    fn retry_transition_caps_model_and_credential_attempts() {
        let exhausted = usize::from(u8::MAX);
        for (model_index, auth_index, expected) in [
            (
                exhausted - 1,
                exhausted - 1,
                ProviderRetryTransition::NextModel,
            ),
            (
                exhausted,
                exhausted - 1,
                ProviderRetryTransition::RotateCredential,
            ),
            (exhausted, exhausted, ProviderRetryTransition::Terminal),
        ] {
            let transition = plan_provider_retry_transition(
                ProviderErrorClass::Transient,
                model_index,
                exhausted + 2,
                auth_index,
                exhausted + 2,
                true,
            );
            assert_eq!(transition, expected);
        }
    }
}
