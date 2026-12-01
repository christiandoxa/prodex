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
    assert_eq!(
        child_argv_plan(false, false, true, 2, true, true).unwrap(),
        vec![
            ChildArgvAction::Super,
            ChildArgvAction::NoSubAgent,
            ChildArgvAction::Presidio,
            ChildArgvAction::RequireTool,
            ChildArgvAction::RequireTool,
            ChildArgvAction::NamedProvider,
            ChildArgvAction::Model,
            ChildArgvAction::Effort,
            ChildArgvAction::Exec,
            ChildArgvAction::Task,
        ]
    );
    assert_eq!(
        child_argv_plan(true, false, false, 0, false, false).unwrap(),
        vec![
            ChildArgvAction::Super,
            ChildArgvAction::NoSubAgent,
            ChildArgvAction::NoPresidio,
            ChildArgvAction::OpenAiProvider,
            ChildArgvAction::Exec,
            ChildArgvAction::Task,
        ]
    );
}

#[test]
fn app_policy_plans_cover_slots_catalogs_recursion_and_child_results() {
    assert_eq!(
        catalog_entry_plan(
            [Some("  "), Some(" model "), None, None, None],
            false,
            false,
            Some("LiSt"),
        )
        .unwrap(),
        CatalogEntryPlan {
            model_id: Some((1, 1, 6)),
            set_id: true,
            selectable: true,
        }
    );
    assert_eq!(
        catalog_entry_plan(
            [Some(" canonical "), Some("lower"), None, None, None],
            false,
            false,
            None,
        )
        .unwrap(),
        CatalogEntryPlan {
            model_id: Some((0, 1, 10)),
            set_id: false,
            selectable: true,
        }
    );
    assert!(
        !catalog_entry_plan([None, None, None, None, None], true, false, Some("list"))
            .unwrap()
            .selectable
    );
    assert!(
        !catalog_entry_plan([None, None, None, None, None], false, true, Some("list"))
            .unwrap()
            .selectable
    );
    assert!(
        !catalog_entry_plan([None, None, None, None, None], false, false, Some(" list "))
            .unwrap()
            .selectable
    );

    assert_eq!(
        recursion_decision(false, false).unwrap(),
        RecursionDecision::Allowed
    );
    assert_eq!(
        recursion_decision(true, false).unwrap(),
        RecursionDecision::Disabled
    );
    assert_eq!(
        recursion_decision(true, true).unwrap(),
        RecursionDecision::InternalLauncher
    );
    assert_eq!(
        recursion_decision(false, true).unwrap(),
        RecursionDecision::Allowed
    );

    assert_eq!(
        slot_plan_step(2, 0, false).unwrap(),
        SlotPlanStep::Candidate { index: 0 }
    );
    assert_eq!(
        slot_plan_step(2, 1, false).unwrap(),
        SlotPlanStep::Candidate { index: 1 }
    );
    assert_eq!(
        slot_plan_step(2, 2, false).unwrap(),
        SlotPlanStep::LimitReached { exit_code: 75 }
    );
    assert_eq!(
        slot_plan_step(2, 0, true).unwrap(),
        SlotPlanStep::Retire { index: 2 }
    );
    assert_eq!(
        slot_plan_step(2, 61, true).unwrap(),
        SlotPlanStep::Retire { index: 63 }
    );
    assert_eq!(
        slot_plan_step(2, 62, true).unwrap(),
        SlotPlanStep::Ensure { index: 0 }
    );
    assert_eq!(
        slot_plan_step(2, 63, true).unwrap(),
        SlotPlanStep::Ensure { index: 1 }
    );
    assert_eq!(slot_plan_step(2, 64, true).unwrap(), SlotPlanStep::Complete);
    assert!(matches!(
        slot_plan_step(0, 0, false),
        Err(MojoError::InvalidInput)
    ));
    assert_eq!(
        slot_plan_step(64, 63, false).unwrap(),
        SlotPlanStep::Candidate { index: 63 }
    );
    assert_eq!(
        slot_plan_step(64, 64, false).unwrap(),
        SlotPlanStep::LimitReached { exit_code: 75 }
    );
    assert_eq!(
        slot_lock_error_action(false, true, false).unwrap(),
        SlotLockErrorAction::TryNext
    );
    assert_eq!(
        slot_lock_error_action(true, false, true).unwrap(),
        SlotLockErrorAction::BlockResize
    );
    assert_eq!(
        slot_lock_error_action(false, false, false).unwrap(),
        SlotLockErrorAction::Propagate
    );

    assert_eq!(
        child_outcome(true, true, true, false).unwrap(),
        ChildOutcomeAction::Cancelled {
            exit_code: 130,
            output_incomplete: true,
        }
    );
    assert_eq!(
        child_outcome(false, false, true, false).unwrap(),
        ChildOutcomeAction::ChildFailed {
            output_incomplete: true,
        }
    );
    assert_eq!(
        child_outcome(false, true, true, true).unwrap(),
        ChildOutcomeAction::OutputIncomplete
    );
    assert_eq!(
        child_outcome(false, true, false, false).unwrap(),
        ChildOutcomeAction::NoOutput
    );
    assert_eq!(
        child_outcome(false, true, false, true).unwrap(),
        ChildOutcomeAction::Success
    );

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

#[test]
fn child_argv_policy_covers_every_provider_and_optional_shape() {
    for provider in [(true, false), (false, true), (false, false)] {
        for presidio in [false, true] {
            for tool_count in [0, 1, 6] {
                for model in [false, true] {
                    for effort in [false, true] {
                        let plan = child_argv_plan(
                            provider.0, provider.1, presidio, tool_count, model, effort,
                        )
                        .unwrap();
                        let expected_presidio = if presidio {
                            ChildArgvAction::Presidio
                        } else {
                            ChildArgvAction::NoPresidio
                        };
                        assert_eq!(plan.first(), Some(&ChildArgvAction::Super));
                        assert_eq!(plan.get(1), Some(&ChildArgvAction::NoSubAgent));
                        assert_eq!(plan.get(2), Some(&expected_presidio));
                        assert_eq!(
                            plan.iter()
                                .filter(|action| **action == ChildArgvAction::RequireTool)
                                .count(),
                            tool_count
                        );
                        assert_eq!(plan.last(), Some(&ChildArgvAction::Task));
                    }
                }
            }
        }
    }
}
