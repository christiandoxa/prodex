use super::*;

#[test]
fn catalog_identity_trims_long_unicode_whitespace() {
    let query = format!("{}{}", "　".repeat(1_400), "gpt-5.6-sol");

    assert_eq!(
        provider_catalog_entry(ProviderId::OpenAi, &query).map(|entry| entry.id.as_str()),
        Some("gpt-5.6-sol")
    );
    assert_eq!(
        crate::provider_model_spec(ProviderId::OpenAi, &query).map(|model| model.id),
        Some("gpt-5.6-sol")
    );
    assert!(
        crate::provider_model_spec(ProviderId::OpenAi, &query)
            .is_some_and(|model| model.matches_id_or_alias(&query))
    );
}

#[test]
fn provider_scoped_catalog_keeps_provider_membership_and_source_order() {
    for provider in [
        ProviderId::OpenAi,
        ProviderId::Anthropic,
        ProviderId::Copilot,
        ProviderId::DeepSeek,
        ProviderId::Gemini,
        ProviderId::Kiro,
        ProviderId::Local,
    ] {
        let expected = provider_catalog_entries()
            .iter()
            .filter(|entry| entry.provider == provider)
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>();
        let actual = provider_catalog_entries_for(provider)
            .into_iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>();

        assert_eq!(actual, expected, "{} catalog scope/order", provider.label());
    }
}

#[test]
fn model_choices_keep_order_and_deduplicate_aliases_and_unicode_custom_ids() {
    let long_alias = format!("{}luna", " ".repeat(4_100));
    let configured = vec![
        "gpt-5.6-sol".to_string(),
        "GPT-5.6-SOL".to_string(),
        long_alias,
        "custom-模型-🦀".to_string(),
        "CUSTOM-模型-🦀".to_string(),
        "tail-model".to_string(),
        "TAIL-MODEL".to_string(),
        "　".to_string(),
    ];

    let choices =
        resolve_provider_model_choices(ProviderId::OpenAi, &configured, Some("current-模型-🦀"));
    let models = choices
        .iter()
        .filter_map(|choice| match choice {
            ProviderModelChoice::Model(model) => Some(model.as_str()),
            ProviderModelChoice::ProviderDefault | ProviderModelChoice::Custom => None,
        })
        .collect::<Vec<_>>();
    let count = |id: &str| models.iter().filter(|model| **model == id).count();

    assert_eq!(choices.first(), Some(&ProviderModelChoice::ProviderDefault));
    assert_eq!(
        choices[1],
        ProviderModelChoice::Model("gpt-6.3-astra".to_string())
    );
    assert_eq!(
        choices[7],
        ProviderModelChoice::Model("gpt-6-luna".to_string())
    );
    assert!(choices.contains(&ProviderModelChoice::Model("gpt-5.6-sol".to_string())));
    assert!(choices.contains(&ProviderModelChoice::Model("gpt-5.6-luna".to_string())));
    assert_eq!(choices.last(), Some(&ProviderModelChoice::Custom));
    assert_eq!(count("gpt-5.6-sol"), 1);
    assert_eq!(count("gpt-5.6-luna"), 1);
    assert_eq!(count("custom-模型-🦀"), 1);
    assert_eq!(count("tail-model"), 1);
    assert_eq!(count("current-模型-🦀"), 1);
    assert!(
        models.iter().position(|model| *model == "custom-模型-🦀")
            < models.iter().position(|model| *model == "tail-model")
    );
    assert!(
        models.iter().position(|model| *model == "tail-model")
            < models.iter().position(|model| *model == "current-模型-🦀")
    );
}

#[test]
fn merge_skips_catalog_aliases_and_case_insensitive_duplicates() {
    let additional = [
        "gpt-5.6-luna".to_string(),
        "account/model:custom".to_string(),
        "ACCOUNT/MODEL:CUSTOM".to_string(),
        "LUNA".to_string(),
        "模型-雪-🦀".to_string(),
        "模型-雪-🦀".to_string(),
        "　".to_string(),
        format!("{}gpt-5.6-sol", " ".repeat(4_100)),
        "tail-model".to_string(),
    ];
    let additional_refs = additional.iter().map(String::as_str).collect::<Vec<_>>();

    assert_eq!(
        merge_provider_catalog_ids(ProviderId::OpenAi, &additional_refs),
        [1, 4, 8]
    );
}

#[test]
fn reasoning_resolves_long_unicode_model_ids_and_rejects_unicode_effort() {
    let query = format!("{}{}", "　".repeat(1_400), "gpt-5.6-luna");
    let resolution =
        provider_model_reasoning_resolution(ProviderId::OpenAi, Some(&query), Some("MAX")).unwrap();

    assert_eq!(
        resolution.model_index,
        provider_catalog_entries_for(ProviderId::OpenAi)
            .iter()
            .position(|entry| entry.id == "gpt-5.6-luna")
    );
    assert_eq!(
        resolution.default_reasoning_effort,
        Some(ProviderReasoningEffort::Medium)
    );
    assert_eq!(
        resolution.selected_reasoning_effort,
        Some(ProviderReasoningEffort::Max)
    );
    assert_eq!(
        provider_model_reasoning_resolution(
            ProviderId::OpenAi,
            Some("gpt-5.6-luna"),
            Some("推論-🦀"),
        ),
        Err(ProviderModelReasoningError::UnsupportedEffort)
    );
}

#[test]
fn omitted_reasoning_metadata_uses_kernel_default_effort_policy() {
    let resolution =
        provider_model_reasoning_resolution(ProviderId::OpenAi, Some("gpt-5.4"), Some("ultra"))
            .unwrap();
    assert_eq!(
        resolution.selected_reasoning_effort,
        Some(ProviderReasoningEffort::Ultra)
    );
    assert_eq!(
        resolution.default_reasoning_effort,
        Some(ProviderReasoningEffort::None)
    );
    assert_eq!(resolution.supported_reasoning_efforts.len(), 8);
}

#[test]
fn openai_retirements_preserve_exact_trimmed_ids() {
    for model in [
        "spark",
        "\u{3000}SpArK\n",
        "gpt-5.3-codex-spark",
        " GPT-5.3-CODEX-SPARK\t",
        "gpt-5.3-spark",
    ] {
        assert!(
            provider_model_is_retired(ProviderId::OpenAi, model),
            "{model:?}"
        );
    }
    for model in [
        "gpt-5.3-codex",
        "gpt-5_3-codex-spark",
        "gpt-5.3 codex-spark",
        "gpt-5.3-codex-spark-preview",
        "gpt-5.3-codex-sparκ",
    ] {
        assert!(
            !provider_model_is_retired(ProviderId::OpenAi, model),
            "{model:?}"
        );
    }
}

#[test]
fn retired_provider_models_cannot_return_through_configured_or_current_choices_04393() {
    for (provider, retired) in [
        (ProviderId::OpenAi, "gpt-5.3-codex-spark"),
        (ProviderId::Anthropic, "claude-opus-4-20250514"),
        (ProviderId::Copilot, "gpt-5.5"),
        (ProviderId::DeepSeek, "deepseek-reasoner"),
        (ProviderId::Gemini, "gemini-3-pro-preview"),
        (ProviderId::Kiro, "claude-sonnet-4"),
    ] {
        let configured = [retired.to_uppercase(), "tenant/custom-model".into()];
        let current = format!("\u{3000}{retired} ");
        let choices = resolve_provider_model_choices(provider, &configured, Some(&current));
        assert!(
            !choices.iter().any(|choice| matches!(choice,
            ProviderModelChoice::Model(id) if id.trim().eq_ignore_ascii_case(retired))),
            "{} reintroduced retired {retired}",
            provider.label()
        );
        assert!(choices.contains(&ProviderModelChoice::Model("tenant/custom-model".into())));
        assert_eq!(choices.first(), Some(&ProviderModelChoice::ProviderDefault));
        assert_eq!(choices.last(), Some(&ProviderModelChoice::Custom));
    }
}

#[test]
fn retired_provider_models_are_absent_from_merged_runtime_catalogs_04393() {
    for (provider, retired) in [
        (ProviderId::Anthropic, "claude-opus-4-20250514"),
        (ProviderId::Copilot, "gemini-3.7-flash"),
        (ProviderId::DeepSeek, "deepseek-chat"),
        (ProviderId::Kiro, "claude-sonnet-4"),
    ] {
        let discovered = [
            serde_json::json!({"id":retired}),
            serde_json::json!({"id":"tenant/new-model"}),
        ];
        let models = merge_provider_model_catalog_json(provider, &discovered).unwrap();
        assert!(
            !models.iter().any(|model| model["id"] == retired),
            "{} runtime catalog reintroduced retired {retired}",
            provider.label()
        );
        assert!(models.iter().any(|model| model["id"] == "tenant/new-model"));
    }
}

#[test]
fn retirement_does_not_cross_provider_entitlement_or_custom_boundaries_04393() {
    for (provider, available) in [
        (ProviderId::OpenAi, "gpt-5.4"), // Still supported with API-key authentication.
        (ProviderId::Anthropic, "claude-opus-4-6"),
        (ProviderId::Copilot, "gpt-5.3-codex"), // Copilot's LTS model.
        (ProviderId::Copilot, "claude-sonnet-4.6"), // Annual-plan entitlement.
        (ProviderId::Gemini, "gemini-2.5-pro"),
        (ProviderId::Gemini, "gemini-3-flash-preview"),
        (ProviderId::Kiro, "gpt-5.6-luna"),
        (ProviderId::Local, "deepseek-chat"),
        (ProviderId::DeepSeek, "deepseek-chat-custom"),
    ] {
        let choices =
            resolve_provider_model_choices(provider, &[available.into()], Some(available));
        assert!(
            choices.contains(&ProviderModelChoice::Model(available.into())),
            "{} lost supported/custom {available}",
            provider.label()
        );
    }
}

#[test]
fn terra_api_metadata_and_supported_effort_are_not_inferred_from_old_terra_04394() {
    let terra = provider_catalog_entry(ProviderId::OpenAi, "gpt-6.1-terra").unwrap();
    assert_eq!(terra.context_window_tokens, Some(1_050_000));
    assert_eq!(terra.max_output_tokens, Some(128_000));
    assert!(terra.feature_flags.vision);
    for effort in ["none", "low", "medium", "high", "xhigh", "max"] {
        assert!(
            provider_model_reasoning_resolution(ProviderId::OpenAi, Some(&terra.id), Some(effort))
                .is_ok()
        );
    }
    assert_eq!(
        provider_model_reasoning_resolution(ProviderId::OpenAi, Some(&terra.id), Some("ultra")),
        Err(ProviderModelReasoningError::UnsupportedEffort)
    );
    assert_eq!(
        provider_catalog_entry(ProviderId::OpenAi, "gpt-5.6-terra")
            .unwrap()
            .id,
        "gpt-5.6-terra"
    );
}

#[test]
fn provider_specific_new_models_preserve_wire_ids_and_aliases_04394() {
    for (provider, id) in [
        (ProviderId::Copilot, "gpt-6.1-terra"),
        (ProviderId::Copilot, "claude-haiku-5.5"),
        (ProviderId::Anthropic, "claude-haiku-5-5"),
        (ProviderId::Copilot, "gemini-4-argon"),
        (ProviderId::Gemini, "gemini-4-argon"),
    ] {
        assert!(
            resolve_provider_model_choices(provider, &[], None)
                .contains(&ProviderModelChoice::Model(id.into()))
        );
    }
    assert_eq!(
        provider_catalog_entry(ProviderId::Copilot, "terra")
            .unwrap()
            .id,
        "gpt-6.1-terra"
    );
    for (alias, native) in [
        ("claude-sonnet-5-5", "claude-sonnet-5.5"),
        ("claude-opus-5-5", "claude-opus-5.5"),
        ("claude-haiku-4-5", "claude-haiku-4.5"),
    ] {
        assert_eq!(
            provider_catalog_entry(ProviderId::Copilot, alias)
                .unwrap()
                .id,
            native
        );
        assert_eq!(
            provider_catalog_entry(ProviderId::Anthropic, alias)
                .unwrap()
                .id,
            alias
        );
    }
    assert!(provider_model_is_retired(
        ProviderId::Copilot,
        "claude-opus-4.7"
    ));
    assert!(!provider_model_is_retired(
        ProviderId::Copilot,
        "claude-sonnet-4.6"
    ));
}

#[test]
fn refreshed_agent_models_are_selectable_with_provider_scoped_metadata_04394() {
    for (provider, model) in [
        (ProviderId::OpenAi, "gpt-6.1-terra"),
        (ProviderId::Copilot, "gpt-6.1-terra"),
        (ProviderId::Anthropic, "claude-haiku-5-5"),
        (ProviderId::Copilot, "claude-haiku-5.5"),
        (ProviderId::Gemini, "gemini-4-argon"),
        (ProviderId::Copilot, "gemini-4-argon"),
        (ProviderId::DeepSeek, "deepseek-flash"),
        (ProviderId::Kiro, "gpt-5.6-sol"),
        (ProviderId::Kiro, "gpt-5.6-terra"),
        (ProviderId::Kiro, "claude-opus-5.5"),
        (ProviderId::Kiro, "claude-sonnet-5.5"),
        (ProviderId::Kiro, "claude-haiku-5.5"),
        (ProviderId::Kiro, "claude-fable-5.1"),
    ] {
        let choice = ProviderModelChoice::Model(model.into());
        assert!(
            resolve_provider_model_choices(provider, &[], None).contains(&choice),
            "{} is missing {model}",
            provider.label()
        );
        let catalog = provider_model_catalog_json(provider);
        assert_eq!(
            catalog.iter().filter(|entry| entry["id"] == model).count(),
            1
        );
        assert!(!provider_model_is_retired(provider, model));
    }
    assert_eq!(
        provider_catalog_entry(ProviderId::OpenAi, "terra")
            .unwrap()
            .id,
        "gpt-6.1-terra"
    );
    assert_eq!(
        provider_catalog_entry(ProviderId::Copilot, "terra")
            .unwrap()
            .id,
        "gpt-6.1-terra"
    );
    assert_eq!(
        provider_catalog_entry(ProviderId::Kiro, "terra")
            .unwrap()
            .id,
        "gpt-5.6-terra"
    );
    assert!(provider_catalog_entry(ProviderId::Kiro, "gpt-6.1-terra").is_none());
    assert!(provider_catalog_entry(ProviderId::Local, "gpt-6.1-terra").is_none());
}

#[test]
fn gpt62_catalog_preserves_native_ids_and_reasoning_contract() {
    for id in ["gpt-6.2-astra", "gpt-6.2-sol"] {
        let entry = provider_catalog_entry(ProviderId::OpenAi, id)
            .expect("GPT-6.2 must be present in the OpenAI catalog");
        assert_eq!(entry.id, id);
        assert_eq!(entry.context_window_tokens, Some(1_050_000));
        assert_eq!(entry.max_output_tokens, Some(128_000));
        assert!(entry.feature_flags.vision && entry.feature_flags.tools);
        assert!(!entry.feature_flags.audio);
        assert!(
            !entry.pricing_known,
            "flat pricing cannot encode context/tier rates"
        );
        let default =
            provider_model_reasoning_resolution(ProviderId::OpenAi, Some(id), None).unwrap();
        assert_eq!(
            default.default_reasoning_effort,
            Some(ProviderReasoningEffort::Low)
        );
        for effort in ["low", "medium", "high", "xhigh", "max", "ultra"] {
            assert!(
                provider_model_reasoning_resolution(ProviderId::OpenAi, Some(id), Some(effort))
                    .is_ok()
            );
        }
        for effort in ["none", "minimal"] {
            assert_eq!(
                provider_model_reasoning_resolution(ProviderId::OpenAi, Some(id), Some(effort)),
                Err(ProviderModelReasoningError::UnsupportedEffort)
            );
        }
        let choices =
            resolve_provider_model_choices(ProviderId::OpenAi, &[id.to_uppercase()], Some(id));
        assert_eq!(
            choices
                .iter()
                .filter(|c| **c == ProviderModelChoice::Model(id.into()))
                .count(),
            1
        );
        let models = provider_model_catalog_json(ProviderId::OpenAi);
        assert_eq!(models.iter().filter(|model| model["id"] == id).count(), 1);
        for provider in [ProviderId::Copilot, ProviderId::Kiro, ProviderId::Local] {
            assert!(
                provider_catalog_entry(provider, id).is_none(),
                "do not invent provider entitlements"
            );
        }
    }
    // Updating the catalog must not silently retarget established aliases or exact IDs.
    for (query, expected) in [
        ("astra", "gpt-6-astra"),
        ("sol", "gpt-6.1-sol"),
        ("gpt-6-astra", "gpt-6-astra"),
        ("gpt-6.1-sol", "gpt-6.1-sol"),
    ] {
        assert_eq!(
            provider_catalog_entry(ProviderId::OpenAi, query)
                .unwrap()
                .id,
            expected
        );
    }
}

#[test]
fn gpt63_catalog_is_selectable_without_retargeting_existing_models() {
    let id = "gpt-6.3-astra";
    let entry = provider_catalog_entry(ProviderId::OpenAi, id)
        .expect("GPT-6.3 Astra must be present in the OpenAI catalog");
    assert_eq!(entry.context_window_tokens, Some(1_050_000));
    assert_eq!(entry.max_output_tokens, Some(128_000));
    assert!(entry.feature_flags.vision && entry.feature_flags.audio && entry.feature_flags.tools);
    assert!(!entry.pricing_known);

    let choices = resolve_provider_model_choices(
        ProviderId::OpenAi,
        &["GPT-6.3-ASTRA".into(), "profile-model".into()],
        Some(id),
    );
    assert_eq!(choices[0], ProviderModelChoice::ProviderDefault);
    assert_eq!(choices[1], ProviderModelChoice::Model(id.into()));
    assert_eq!(
        choices
            .iter()
            .filter(|choice| **choice == ProviderModelChoice::Model(id.into()))
            .count(),
        1
    );
    assert!(choices.contains(&ProviderModelChoice::Model("gpt-6.2-astra".into())));
    assert!(choices.contains(&ProviderModelChoice::Model("profile-model".into())));
    assert_eq!(
        provider_catalog_entry(ProviderId::OpenAi, "astra")
            .unwrap()
            .id,
        "gpt-6-astra"
    );

    let resolution =
        provider_model_reasoning_resolution(ProviderId::OpenAi, Some(id), None).unwrap();
    assert_eq!(
        resolution.default_reasoning_effort,
        Some(ProviderReasoningEffort::Low)
    );
    for effort in ["low", "medium", "high", "xhigh", "max", "ultra"] {
        assert!(
            provider_model_reasoning_resolution(ProviderId::OpenAi, Some(id), Some(effort)).is_ok()
        );
    }
    for effort in ["none", "minimal"] {
        assert_eq!(
            provider_model_reasoning_resolution(ProviderId::OpenAi, Some(id), Some(effort)),
            Err(ProviderModelReasoningError::UnsupportedEffort)
        );
    }

    let catalog = provider_model_catalog_json(ProviderId::OpenAi);
    assert_eq!(catalog.iter().filter(|model| model["id"] == id).count(), 1);
    for provider in [ProviderId::Copilot, ProviderId::Kiro, ProviderId::Local] {
        assert!(provider_catalog_entry(provider, id).is_none());
    }
}
