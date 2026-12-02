use crate::KernelError;
mod catalog_unsigned;
pub use catalog_unsigned::{CatalogUnsignedPlan, catalog_unsigned_value};

mod types;
pub use types::{
    ExternalCatalogProviderClass, ExternalCatalogStaticModel, ExternalProviderAliasPlan,
    ExternalProviderConfigError, ExternalProviderNumericConfig, ExternalProviderNumericField,
    ExternalProviderNumericIssue, ProfileImportSourceClass, RuntimeDeepSeekWebSearchToken,
    RuntimeExternalProviderClass, RuntimeModelProviderClass, RuntimeOpenAiScalarPolicy,
};

mod model_catalog;
pub use model_catalog::{
    deepseek_catalog_model_metadata, deepseek_catalog_static_model,
    deepseek_catalog_static_model_count, deepseek_catalog_static_models,
    external_catalog_model_find_exact, external_catalog_model_metadata,
    external_catalog_static_model, external_catalog_static_model_count,
    external_catalog_static_models,
};

fn token_class<T: Copy>(value: &str, tokens: &[(&str, T)]) -> Option<T> {
    tokens
        .iter()
        .find_map(|&(token, class)| value.eq_ignore_ascii_case(token).then_some(class))
}

pub fn external_provider_alias(
    value: &str,
) -> Result<Option<ExternalProviderAliasPlan>, KernelError> {
    use ExternalProviderAliasPlan as Alias;
    use RuntimeExternalProviderClass as Class;

    let value = value.trim();
    Ok(match runtime_external_provider_class(value)? {
        Some(Class::Anthropic) => Some(Alias::Anthropic),
        Some(Class::Copilot) => Some(Alias::Copilot),
        Some(Class::DeepSeek) => Some(Alias::DeepSeek),
        Some(Class::Gemini) => Some(Alias::Gemini),
        Some(Class::Kiro) => Some(Alias::Kiro),
        Some(Class::GeminiOauth | Class::GeminiNative | Class::Antigravity) => None,
        None if value.eq_ignore_ascii_case("opencode")
            || value.eq_ignore_ascii_case("opencode-go") =>
        {
            Some(Alias::OpenCode)
        }
        None => None,
    })
}

pub fn runtime_external_provider_class(
    value: &str,
) -> Result<Option<RuntimeExternalProviderClass>, KernelError> {
    use RuntimeExternalProviderClass as Class;
    Ok(token_class(
        value,
        &[
            ("anthropic", Class::Anthropic),
            ("claude", Class::Anthropic),
            ("copilot", Class::Copilot),
            ("github-copilot", Class::Copilot),
            ("github_copilot", Class::Copilot),
            ("deepseek", Class::DeepSeek),
            ("gemini", Class::Gemini),
            ("gemini-oauth", Class::GeminiOauth),
            ("kiro", Class::Kiro),
            ("gemini-native", Class::GeminiNative),
            ("antigravity", Class::Antigravity),
        ],
    ))
}

pub fn profile_import_source_class(
    value: &str,
) -> Result<Option<ProfileImportSourceClass>, KernelError> {
    use ProfileImportSourceClass as Class;
    Ok(token_class(
        value,
        &[
            ("claude", Class::Claude),
            ("copilot", Class::Copilot),
            ("kiro", Class::Kiro),
        ],
    ))
}

pub fn runtime_openai_scalar_policy(
    operation: RuntimeOpenAiScalarPolicy,
    value: &str,
) -> Result<bool, KernelError> {
    let value = value.trim();
    let is_gpt6_model = || {
        [
            "gpt-6-astra",
            "gpt-6.1-sol",
            "gpt-6.1-terra",
            "gpt-6-sol",
            "gpt-6-luna",
        ]
        .iter()
        .any(|model| value.eq_ignore_ascii_case(model))
    };
    Ok(match operation {
        RuntimeOpenAiScalarPolicy::ProviderName => value.eq_ignore_ascii_case("openai"),
        RuntimeOpenAiScalarPolicy::LargeContextModel => {
            value
                .as_bytes()
                .get(..5)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"gpt-5"))
                || value.eq_ignore_ascii_case("codex-auto-review")
                || is_gpt6_model()
        }
        RuntimeOpenAiScalarPolicy::PreferMaxContextModel => {
            ["gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna"]
                .iter()
                .any(|model| value.eq_ignore_ascii_case(model))
                || is_gpt6_model()
        }
    })
}

pub fn runtime_model_provider_class(
    value: &str,
) -> Result<Option<RuntimeModelProviderClass>, KernelError> {
    use RuntimeModelProviderClass as Class;
    Ok(token_class(
        value,
        &[
            ("prodex-local", Class::Local),
            ("prodex-deepseek", Class::DeepSeek),
            ("prodex-gemini", Class::Gemini),
            ("prodex-anthropic", Class::Anthropic),
            ("prodex-copilot", Class::Copilot),
            ("prodex-kiro", Class::Kiro),
        ],
    ))
}

pub fn runtime_bool_token(value: &str) -> Result<Option<bool>, KernelError> {
    Ok(crate::provider_boolean_token::classify_boolean_token(value))
}

pub fn runtime_ci_truth_token(value: &str) -> Result<bool, KernelError> {
    Ok(["1", "true", "yes"]
        .iter()
        .any(|token| value.eq_ignore_ascii_case(token)))
}

pub fn runtime_deepseek_web_search_token(
    value: &str,
) -> Result<Option<RuntimeDeepSeekWebSearchToken>, KernelError> {
    use RuntimeDeepSeekWebSearchToken as Token;
    Ok(token_class(
        value,
        &[
            ("auto", Token::Auto),
            ("off", Token::Off),
            ("disabled", Token::Off),
            ("disable", Token::Off),
            ("openai_chat", Token::OpenAiChat),
            ("openai-chat", Token::OpenAiChat),
            ("chat", Token::OpenAiChat),
            ("anthropic", Token::Anthropic),
        ],
    ))
}

pub fn toml_string_literal(value: &str) -> Result<String, KernelError> {
    let capacity = value
        .len()
        .checked_mul(2)
        .and_then(|length| length.checked_add(2))
        .filter(|&length| i64::try_from(length).is_ok())
        .ok_or(KernelError::InvalidInput)?;
    let mut output = String::with_capacity(capacity);
    output.push('"');
    for character in value.chars() {
        if matches!(character, '"' | '\\') {
            output.push('\\');
        }
        output.push(character);
    }
    output.push('"');
    Ok(output)
}

pub struct ProviderConfigInput<'a> {
    pub provider_id: &'a str,
    pub provider_name: &'a str,
    pub base_url: &'a str,
    pub model: &'a str,
    pub web_search: &'a str,
    pub context_window: usize,
    pub auto_compact_token_limit: usize,
    pub image_generation: bool,
}

fn configured_token_limit(
    value: Option<&str>,
    default: u64,
    field: ExternalProviderNumericField,
) -> Result<u64, ExternalProviderConfigError> {
    let Some(value) = value else {
        return Ok(default);
    };
    let issue = match catalog_unsigned_value(value).map_err(ExternalProviderConfigError::Kernel)? {
        CatalogUnsignedPlan::Value(value) => return Ok(value),
        CatalogUnsignedPlan::Empty => ExternalProviderNumericIssue::Empty,
        CatalogUnsignedPlan::Whitespace => ExternalProviderNumericIssue::Whitespace,
        CatalogUnsignedPlan::InvalidUnsignedInteger { .. } => {
            ExternalProviderNumericIssue::InvalidUnsignedInteger
        }
        CatalogUnsignedPlan::TooSmall => ExternalProviderNumericIssue::MustBeGreaterThanOne,
    };
    Err(ExternalProviderConfigError::InvalidValue { field, issue })
}

/// Validates configured limits and clamps compacting below the context window.
pub fn external_provider_numeric_config(
    context_window: Option<&str>,
    default_context_window: u64,
    auto_compact_token_limit: Option<&str>,
    default_auto_compact_token_limit: u64,
) -> Result<ExternalProviderNumericConfig, ExternalProviderConfigError> {
    use ExternalProviderNumericField as Field;
    let context_window =
        configured_token_limit(context_window, default_context_window, Field::ContextWindow)?;
    let compact = configured_token_limit(
        auto_compact_token_limit,
        default_auto_compact_token_limit,
        Field::AutoCompactTokenLimit,
    )?;
    Ok(ExternalProviderNumericConfig {
        context_window,
        auto_compact_token_limit: compact.min(context_window.saturating_sub(1)),
    })
}

/// Apply provider defaults and explicit context and compact limits.
/// The caller resolves any model catalog override before passing `default_context_window`.
pub fn external_provider_token_limits(
    is_copilot: bool,
    default_context_window: u64,
    default_auto_compact_token_limit: u64,
    context_window: Option<u64>,
    auto_compact_token_limit: Option<u64>,
) -> Result<ExternalProviderNumericConfig, KernelError> {
    let context_window = context_window
        .filter(|&value| value > 1)
        .unwrap_or(default_context_window);
    let default_compact = if is_copilot {
        context_window.saturating_mul(95) / 100
    } else {
        default_auto_compact_token_limit
    };
    let compact = auto_compact_token_limit
        .filter(|&value| value > 0)
        .unwrap_or(default_compact);
    Ok(ExternalProviderNumericConfig {
        context_window,
        auto_compact_token_limit: compact.min(context_window.saturating_sub(1)),
    })
}

pub fn provider_config_entries(input: ProviderConfigInput<'_>) -> Result<Vec<String>, KernelError> {
    let prefix = format!("model_providers.{}", input.provider_id);
    let requires_openai_auth = !input.provider_id.eq_ignore_ascii_case("prodex-opencode");
    let provider_id = toml_string_literal(input.provider_id)?;
    let name = toml_string_literal(input.provider_name)?;
    let base_url = toml_string_literal(input.base_url)?;
    let model = toml_string_literal(input.model)?;
    let web_search = toml_string_literal(input.web_search)?;
    Ok(vec![
        format!("model_provider={provider_id}"),
        format!("model={model}"),
        format!("{prefix}.name={name}"),
        format!("{prefix}.base_url={base_url}"),
        format!("{prefix}.wire_api=\"responses\""),
        format!("{prefix}.requires_openai_auth={requires_openai_auth}"),
        format!("{prefix}.supports_websockets=false"),
        format!("model_context_window={}", input.context_window),
        format!(
            "model_auto_compact_token_limit={}",
            input.auto_compact_token_limit
        ),
        "model_reasoning_summary=\"none\"".to_owned(),
        format!("web_search={web_search}"),
        "features.apps=false".to_owned(),
        "features.js_repl=false".to_owned(),
        format!("features.image_generation={}", input.image_generation),
    ])
}

#[cfg(test)]
#[path = "super_provider_config/tests.rs"]
mod tests;
