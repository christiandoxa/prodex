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
