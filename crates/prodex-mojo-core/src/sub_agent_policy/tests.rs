use super::*;

#[test]
fn sub_agent_policy_kernel_matches_public_cli_contract() {
    assert_eq!(provider_url_violation(true, true), None);
    assert_eq!(
        provider_url_violation(true, false),
        Some(ProviderUrlViolation::LocalRequiresUrl)
    );
    assert_eq!(
        provider_url_violation(false, true),
        Some(ProviderUrlViolation::NonLocalRejectsUrl)
    );
}

#[test]
fn config_errors_follow_validation_order() {
    assert_eq!(
        config_validation_plan(
            Some(" \t"),
            ConfigReasoningState::Unsupported,
            ConfigUrlState::Invalid,
            true,
        ),
        ConfigValidationAction::ModelNonempty
    );
    assert_eq!(
        config_validation_plan(
            Some("model"),
            ConfigReasoningState::Unsupported,
            ConfigUrlState::Invalid,
            true,
        ),
        ConfigValidationAction::UnsupportedReasoning
    );
    assert_eq!(
        config_validation_plan(
            Some("model"),
            ConfigReasoningState::Valid,
            ConfigUrlState::Invalid,
            true,
        ),
        ConfigValidationAction::InvalidUrl
    );
    assert_eq!(
        config_validation_plan(
            Some("model"),
            ConfigReasoningState::Absent,
            ConfigUrlState::Absent,
            true,
        ),
        ConfigValidationAction::LocalRequiresUrl
    );
    assert_eq!(
        config_validation_plan(
            None,
            ConfigReasoningState::Absent,
            ConfigUrlState::Absent,
            false,
        ),
        ConfigValidationAction::Valid
    );
    assert_eq!(
        config_validation_plan(
            Some(" "),
            ConfigReasoningState::InvalidCatalog,
            ConfigUrlState::Invalid,
            false,
        ),
        ConfigValidationAction::ModelNonempty
    );
    assert_eq!(
        config_validation_plan(
            Some("model"),
            ConfigReasoningState::InvalidCatalog,
            ConfigUrlState::Invalid,
            false,
        ),
        ConfigValidationAction::InvalidReasoningCatalog
    );
}
