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
