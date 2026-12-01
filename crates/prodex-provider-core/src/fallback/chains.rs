//! Provider model fallback chains and canonical model helpers.

mod rules;

use std::collections::HashSet;

use crate::ProviderId;

const COMBO_SEPARATORS: [char; 4] = [',', ';', '|', '>'];

fn fallback_models(provider: ProviderId, model: &str) -> impl Iterator<Item = &str> {
    let model = model.trim();
    // Only space and tab are ignored when deciding whether the explicit combo
    // syntax has a component. Each selected model is then Unicode-trimmed.
    let combo = model.strip_prefix("combo:").filter(|combo| {
        combo
            .split(COMBO_SEPARATORS)
            .any(|part| !part.trim_matches([' ', '\t']).is_empty())
    });
    let aliases = if combo.is_none() {
        rules::configured_models(provider, model)
    } else {
        &[]
    };
    let explicit = (combo.is_none() && aliases.is_empty() && !model.is_empty()).then_some(model);
    combo
        .into_iter()
        .flat_map(|combo| {
            combo
                .split(COMBO_SEPARATORS)
                .map(str::trim)
                .filter(|part| !part.is_empty())
        })
        .chain(aliases.iter().copied())
        .chain(explicit)
}

pub fn provider_model_fallback_chain(provider: ProviderId, model: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    fallback_models(provider, provider_wire_model(provider, model))
        .filter(|model| seen.insert(model.to_ascii_lowercase()))
        .map(str::to_owned)
        .collect()
}

pub fn provider_canonical_model(provider: ProviderId, model: &str) -> String {
    let model = provider_wire_model(provider, model);
    fallback_models(provider, model)
        .next()
        .unwrap_or(model)
        .to_owned()
}

// Preserve generic aliases while adapting explicit legacy Claude IDs to Copilot wire IDs.
fn provider_wire_model(provider: ProviderId, model: &str) -> &str {
    if provider == ProviderId::Copilot
        && model
            .trim()
            .as_bytes()
            .get(..b"claude-".len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"claude-"))
    {
        crate::provider_catalog_entry(provider, model)
            .map(|entry| entry.id.as_str())
            .unwrap_or(model)
    } else {
        model
    }
}

pub fn provider_gemini_retain_code_assist_models(model_chain: &mut Vec<String>) {
    model_chain.retain(|model| {
        let model = model.trim();
        !matches!(model, "gemini-3.5-flash" | "gemini-3-flash") && !model.contains("customtools")
    });
}

pub fn provider_model_allows_session_memory(model: &str) -> bool {
    let model = model.trim();
    model.is_empty() || model.eq_ignore_ascii_case("auto") || model.eq_ignore_ascii_case("default")
}

#[test]
fn model_fallback_matches_expected_provider_cases() {
    let cases: &[(ProviderId, &str, &[&str])] = &[
        (
            ProviderId::Anthropic,
            "",
            &["claude-sonnet-5-5", "claude-opus-5-5", "claude-haiku-4-5"],
        ),
        (
            ProviderId::Anthropic,
            "best",
            &["claude-opus-5-5", "claude-sonnet-5-5"],
        ),
        (
            ProviderId::Anthropic,
            "pro",
            &["claude-sonnet-5-5", "claude-opus-5-5"],
        ),
        (
            ProviderId::Copilot,
            "",
            &["gpt-6-astra", "gpt-6.1-sol", "gpt-5.3-codex"],
        ),
        (
            ProviderId::Copilot,
            "astra",
            &["gpt-6-astra", "gpt-6.1-sol", "gpt-6-luna"],
        ),
        (
            ProviderId::Copilot,
            "sol",
            &["gpt-6.1-sol", "gpt-6-sol", "gpt-6-luna"],
        ),
        (ProviderId::Copilot, "luna", &["gpt-6-luna", "gpt-6.1-sol"]),
        (
            ProviderId::Copilot,
            "sonnet",
            &["claude-sonnet-5.5", "gpt-6.1-sol", "gpt-5.3-codex"],
        ),
        (
            ProviderId::Copilot,
            "gemini",
            &["gemini-3.8-flash", "gpt-6.1-sol", "gpt-5.3-codex"],
        ),
        (
            ProviderId::Gemini,
            "",
            &[
                "gemini-3.1-pro-preview",
                "gemini-3.8-flash",
                "gemini-3.7-flash",
                "gemini-3.6-flash",
                "gemini-3.5-flash",
                "gemini-3-flash-preview",
                "gemini-2.5-pro",
                "gemini-2.5-flash",
            ],
        ),
        (
            ProviderId::Gemini,
            "flash",
            &[
                "gemini-3.8-flash",
                "gemini-3.7-flash",
                "gemini-3.6-flash",
                "gemini-3.5-flash",
                "gemini-3-flash-preview",
                "gemini-2.5-flash",
            ],
        ),
        (
            ProviderId::Gemini,
            "flash-lite",
            &[
                "gemini-3.5-flash-lite",
                "gemini-3.1-flash-lite",
                "gemini-2.5-flash-lite",
            ],
        ),
        (
            ProviderId::Gemini,
            "gemini-3-pro-preview",
            &[
                "gemini-3.1-pro-preview",
                "gemini-3.8-flash",
                "gemini-2.5-pro",
            ],
        ),
        (
            ProviderId::Gemini,
            "gemini-3.8-flash",
            &[
                "gemini-3.8-flash",
                "gemini-3.7-flash",
                "gemini-3.6-flash",
                "gemini-3.5-flash",
                "gemini-2.5-flash",
            ],
        ),
        (
            ProviderId::DeepSeek,
            "",
            &["deepseek-v4-pro", "deepseek-flash"],
        ),
        (
            ProviderId::DeepSeek,
            "flash",
            &["deepseek-flash", "deepseek-v4-pro"],
        ),
        (ProviderId::Kiro, "", &["auto"]),
        (ProviderId::Kiro, "claude", &["auto"]),
        (ProviderId::OpenAi, "custom-model", &["custom-model"]),
        (ProviderId::Local, "local-model", &["local-model"]),
        (ProviderId::Local, "", &[]),
    ];

    for (provider, model, expected) in cases {
        assert_eq!(
            provider_model_fallback_chain(*provider, model),
            expected
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<_>>(),
            "provider={provider:?} model={model:?}"
        );
    }
}

#[test]
fn model_fallback_preserves_combo_and_unrecognized_model_values() {
    let cases = [
        (
            "combo:Alpha, alpha;Beta|gamma>beta",
            vec!["Alpha", "Beta", "gamma"],
        ),
        ("combo:,,,", vec!["combo:,,,"]),
        ("combo: \u{3000}Alpha\t, Beta", vec!["Alpha", "Beta"]),
        ("COMBO:Alpha,beta", vec!["COMBO:Alpha,beta"]),
        ("combo:É|é|A>a", vec!["É", "é", "A"]),
        (" \u{2003}模型-custom\u{3000} ", vec!["模型-custom"]),
    ];

    for (model, expected) in cases {
        assert_eq!(
            provider_model_fallback_chain(ProviderId::OpenAi, model),
            expected.into_iter().map(str::to_string).collect::<Vec<_>>(),
            "model={model:?}"
        );
    }
}

#[test]
fn model_fallback_grows_for_large_values() {
    for length in [4_096, 4_097] {
        let long_model = "x".repeat(length);
        assert_eq!(
            provider_model_fallback_chain(ProviderId::OpenAi, &long_model),
            vec![long_model]
        );
    }

    let models = [
        "model-0", "model-1", "model-2", "model-3", "model-4", "model-5", "model-6", "model-7",
        "model-8", "model-9", "model-10", "model-11", "model-12", "model-13", "model-14",
        "model-15", "model-16", "model-17", "model-18", "model-19", "model-20", "model-21",
        "model-22", "model-23", "model-24", "model-25", "model-26", "model-27", "model-28",
        "model-29", "model-30", "model-31", "model-32",
    ];
    for count in [32, 33] {
        let expected = &models[..count];
        let combo = format!("combo:{}", expected.join(","));
        assert_eq!(
            provider_model_fallback_chain(ProviderId::OpenAi, &combo),
            expected
                .iter()
                .map(|model| (*model).to_string())
                .collect::<Vec<_>>()
        );
    }

    let models = (0..2_049)
        .map(|index| format!("model-{index}"))
        .collect::<Vec<_>>();
    let combo = format!("combo:{}", models.join(","));
    assert_eq!(
        provider_model_fallback_chain(ProviderId::OpenAi, &combo),
        models
    );
}

#[test]
fn provider_fallback_head_and_code_assist_filter_reach_callers() {
    assert_eq!(
        provider_canonical_model(ProviderId::Gemini, "flash"),
        "gemini-3.8-flash"
    );
    assert_eq!(provider_canonical_model(ProviderId::OpenAi, "  "), "  ");

    let unicode_empty_combo = " combo:\u{3000},\t ";
    assert!(provider_model_fallback_chain(ProviderId::OpenAi, unicode_empty_combo).is_empty());
    assert_eq!(
        provider_canonical_model(ProviderId::OpenAi, unicode_empty_combo),
        unicode_empty_combo
    );

    let mut chain = [
        "gemini-3-pro-preview",
        "gemini-3.1-pro-preview-customtools",
        "\u{3000}gemini-3.5-flash\u{2003}",
        "gemini-3-flash",
        "gemini-2.5-flash",
        "gemini-3.1-CustomTools",
        " GEMINI-3.5-FLASH ",
        "",
        "\u{3000}",
    ]
    .map(str::to_string)
    .to_vec();

    provider_gemini_retain_code_assist_models(&mut chain);

    assert_eq!(
        chain,
        [
            "gemini-3-pro-preview",
            "gemini-2.5-flash",
            "gemini-3.1-CustomTools",
            " GEMINI-3.5-FLASH ",
            "",
            "\u{3000}",
        ]
        .map(str::to_string)
        .to_vec()
    );
    let mut long_chain = vec!["x".repeat(4_097)];
    provider_gemini_retain_code_assist_models(&mut long_chain);
    assert_eq!(long_chain, ["x".repeat(4_097)]);
}

#[test]
fn copilot_wire_spelling_preserves_legacy_ids_without_changing_native_anthropic_04394() {
    for model in ["claude-sonnet-5-5", " CLAUDE-SONNET-5.5 "] {
        assert_eq!(
            provider_model_fallback_chain(ProviderId::Copilot, model),
            ["claude-sonnet-5.5"]
        );
        assert_eq!(
            provider_canonical_model(ProviderId::Copilot, model),
            "claude-sonnet-5.5"
        );
    }
    assert_eq!(
        provider_canonical_model(ProviderId::Anthropic, "claude-sonnet-5-5"),
        "claude-sonnet-5-5"
    );
    assert_eq!(
        provider_canonical_model(ProviderId::Copilot, "sonnet"),
        "claude-sonnet-5.5"
    );
    assert_eq!(
        provider_canonical_model(ProviderId::Copilot, "terra"),
        "gpt-6.1-terra"
    );
}
