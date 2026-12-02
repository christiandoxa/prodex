use super::{ExternalCatalogProviderClass, ExternalCatalogStaticModel};
use crate::KernelError;

type CatalogEntry = (&'static str, &'static str, &'static str);

const ANTHROPIC: &[CatalogEntry] = &[
    (
        "auto",
        "Claude Auto",
        "Anthropic auto model routed through the Prodex Responses adapter.",
    ),
    (
        "opus",
        "Claude Opus",
        "Claude Opus alias routed through the Prodex Responses adapter.",
    ),
    (
        "sonnet",
        "Claude Sonnet",
        "Claude Sonnet alias routed through the Prodex Responses adapter.",
    ),
    (
        "haiku",
        "Claude Haiku",
        "Claude Haiku alias routed through the Prodex Responses adapter.",
    ),
    (
        "claude-opus-4-8",
        "Claude Opus 4.8",
        "Claude Opus 4.8 routed through the Prodex Responses adapter.",
    ),
    (
        "claude-sonnet-4-6",
        "Claude Sonnet 4.6",
        "Claude Sonnet 4.6 routed through the Prodex Responses adapter.",
    ),
    (
        "claude-haiku-4-5",
        "Claude Haiku 4.5",
        "Claude Haiku 4.5 routed through the Prodex Responses adapter.",
    ),
    (
        "claude-opus-4-6",
        "Claude Opus 4.6",
        "Claude Opus 4.6 routed through the Prodex Responses adapter.",
    ),
    (
        "claude-opus-4-20250514",
        "Claude Opus 4",
        "Claude Opus 4 routed through the Prodex Responses adapter.",
    ),
];

const COPILOT: &[CatalogEntry] = &[
    (
        "auto",
        "GitHub Copilot Auto",
        "GitHub Copilot auto model routed through the Prodex Responses adapter.",
    ),
    (
        "codex",
        "GitHub Copilot Codex",
        "GitHub Copilot Codex alias routed through the Prodex Responses adapter.",
    ),
    (
        "gpt-5.3-codex",
        "GPT-5.3 Codex",
        "GPT-5.3 Codex routed through GitHub Copilot.",
    ),
    (
        "gpt-5.5",
        "GPT-5.5",
        "GPT-5.5 routed through GitHub Copilot.",
    ),
    (
        "gpt-5.4",
        "GPT-5.4",
        "GPT-5.4 routed through GitHub Copilot.",
    ),
    (
        "gpt-5.4-mini",
        "GPT-5.4 Mini",
        "GPT-5.4 Mini routed through GitHub Copilot.",
    ),
    (
        "gpt-5.4-nano",
        "GPT-5.4 Nano",
        "GPT-5.4 Nano routed through GitHub Copilot.",
    ),
    (
        "gpt-5-mini",
        "GPT-5 Mini",
        "GPT-5 Mini routed through GitHub Copilot.",
    ),
    (
        "claude-sonnet-4-6",
        "Claude Sonnet 4.6",
        "Claude Sonnet 4.6 routed through GitHub Copilot.",
    ),
    (
        "claude-opus-4-8",
        "Claude Opus 4.8",
        "Claude Opus 4.8 routed through GitHub Copilot.",
    ),
    (
        "claude-opus-4-7",
        "Claude Opus 4.7",
        "Claude Opus 4.7 routed through GitHub Copilot.",
    ),
    (
        "claude-opus-4-6-fast",
        "Claude Opus 4.6 Fast",
        "Claude Opus 4.6 Fast routed through GitHub Copilot.",
    ),
    (
        "claude-opus-4-6",
        "Claude Opus 4.6",
        "Claude Opus 4.6 routed through GitHub Copilot.",
    ),
    (
        "claude-opus-4-5",
        "Claude Opus 4.5",
        "Claude Opus 4.5 routed through GitHub Copilot.",
    ),
    (
        "claude-fable-5",
        "Claude Fable 5",
        "Claude Fable 5 routed through GitHub Copilot.",
    ),
    (
        "claude-sonnet-4-5",
        "Claude Sonnet 4.5",
        "Claude Sonnet 4.5 routed through GitHub Copilot.",
    ),
    (
        "claude-haiku-4-5",
        "Claude Haiku 4.5",
        "Claude Haiku 4.5 routed through GitHub Copilot.",
    ),
    (
        "gemini-3.1-pro-preview",
        "Gemini 3.1 Pro Preview",
        "Gemini 3.1 Pro Preview routed through GitHub Copilot.",
    ),
    (
        "gemini-2.5-pro",
        "Gemini 2.5 Pro",
        "Gemini 2.5 Pro routed through GitHub Copilot.",
    ),
    (
        "gemini-3-flash",
        "Gemini 3 Flash",
        "Gemini 3 Flash routed through GitHub Copilot.",
    ),
    (
        "gemini-3.5-flash",
        "Gemini 3.5 Flash",
        "Gemini 3.5 Flash routed through GitHub Copilot.",
    ),
    (
        "mai-code-1-flash",
        "MAI-Code-1-Flash",
        "MAI-Code-1-Flash routed through GitHub Copilot.",
    ),
    (
        "raptor-mini",
        "Raptor Mini",
        "Raptor Mini routed through GitHub Copilot.",
    ),
    (
        "gpt-5.1-codex",
        "GPT-5.1 Codex",
        "Legacy GPT-5.1 Codex entry kept for GitHub Copilot compatibility.",
    ),
];

const KIRO: &[CatalogEntry] = &[
    (
        "auto",
        "Kiro Auto",
        "Kiro selects the model for the task using the imported account catalog.",
    ),
    (
        "gpt-5.6-luna",
        "GPT-5.6 Luna",
        "GPT-5.6 Luna model exposed through Kiro CLI.",
    ),
];

const DEEPSEEK: &[CatalogEntry] = &[
    (
        "auto",
        "DeepSeek Auto",
        "Prodex DeepSeek fallback chain routed through current DeepSeek models.",
    ),
    (
        "pro",
        "DeepSeek Pro",
        "Prodex DeepSeek Pro alias routed through DeepSeek V4 Pro.",
    ),
    (
        "flash",
        "DeepSeek Flash",
        "Prodex DeepSeek Flash alias routed through current DeepSeek Flash.",
    ),
    (
        "deepseek-v4-pro",
        "DeepSeek V4 Pro",
        "DeepSeek V4 Pro routed through the Prodex Responses adapter.",
    ),
    (
        "deepseek-v4-flash",
        "DeepSeek V4 Flash",
        "DeepSeek V4 Flash routed through the Prodex Responses adapter.",
    ),
    (
        "deepseek-chat",
        "DeepSeek Chat",
        "DeepSeek chat compatibility model routed through the Prodex Responses adapter.",
    ),
    (
        "deepseek-reasoner",
        "DeepSeek Reasoner",
        "DeepSeek reasoner compatibility model routed through the Prodex Responses adapter.",
    ),
    (
        "deepseek-flash",
        "DeepSeek V4.1 Flash",
        "Current DeepSeek Flash routed through the Prodex Responses adapter.",
    ),
];

fn external_catalog(provider: ExternalCatalogProviderClass) -> &'static [CatalogEntry] {
    match provider {
        ExternalCatalogProviderClass::Anthropic => ANTHROPIC,
        ExternalCatalogProviderClass::Copilot => COPILOT,
        ExternalCatalogProviderClass::Kiro => KIRO,
    }
}

fn model_record((slug, display_name, description): CatalogEntry) -> ExternalCatalogStaticModel {
    ExternalCatalogStaticModel {
        slug: slug.to_owned(),
        display_name: display_name.to_owned(),
        description: description.to_owned(),
    }
}

fn find_model(catalog: &[CatalogEntry], model: &str) -> Option<usize> {
    catalog
        .iter()
        .position(|(slug, _, _)| slug.eq_ignore_ascii_case(model))
}

pub fn external_catalog_static_model_count(
    provider: ExternalCatalogProviderClass,
) -> Result<usize, KernelError> {
    Ok(external_catalog(provider).len())
}

pub fn external_catalog_static_model(
    provider: ExternalCatalogProviderClass,
    index: usize,
) -> Result<ExternalCatalogStaticModel, KernelError> {
    external_catalog(provider)
        .get(index)
        .copied()
        .map(model_record)
        .ok_or(KernelError::InvalidInput)
}

pub fn external_catalog_static_models(
    provider: ExternalCatalogProviderClass,
) -> Result<Vec<ExternalCatalogStaticModel>, KernelError> {
    Ok(external_catalog(provider)
        .iter()
        .copied()
        .map(model_record)
        .collect())
}

pub fn external_catalog_model_find_exact(
    provider: ExternalCatalogProviderClass,
    model: &str,
) -> Result<Option<usize>, KernelError> {
    Ok(find_model(external_catalog(provider), model))
}

pub fn external_catalog_model_metadata(
    provider: ExternalCatalogProviderClass,
    model: &str,
) -> Result<Option<ExternalCatalogStaticModel>, KernelError> {
    let catalog = external_catalog(provider);
    Ok(find_model(catalog, model).map(|index| model_record(catalog[index])))
}

pub fn deepseek_catalog_static_model_count() -> Result<usize, KernelError> {
    Ok(DEEPSEEK.len())
}

pub fn deepseek_catalog_static_model(
    index: usize,
) -> Result<ExternalCatalogStaticModel, KernelError> {
    DEEPSEEK
        .get(index)
        .copied()
        .map(model_record)
        .ok_or(KernelError::InvalidInput)
}

pub fn deepseek_catalog_static_models() -> Result<Vec<ExternalCatalogStaticModel>, KernelError> {
    Ok(DEEPSEEK.iter().copied().map(model_record).collect())
}

pub fn deepseek_catalog_model_metadata(
    model: &str,
) -> Result<Option<ExternalCatalogStaticModel>, KernelError> {
    Ok(find_model(DEEPSEEK, model.trim()).map(|index| model_record(DEEPSEEK[index])))
}
