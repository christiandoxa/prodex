use crate::MojoError;
mod catalog_unsigned;
pub use catalog_unsigned::{CatalogUnsignedPlan, catalog_unsigned_value};

const ABI_VERSION: i64 = 1;

mod types;
pub use types::{
    ExternalCatalogProviderClass, ExternalCatalogStaticModel, ExternalProviderAliasPlan,
    ExternalProviderConfigError, ExternalProviderNumericConfig, ExternalProviderNumericField,
    ExternalProviderNumericIssue, ProfileImportSourceClass, RuntimeDeepSeekWebSearchToken,
    RuntimeExternalProviderClass, RuntimeModelProviderClass, RuntimeOpenAiScalarPolicy,
};

unsafe extern "C" {
    fn prodex_external_catalog_model_count_v1(abi_version: i64, provider: i64) -> i64;

    fn prodex_external_catalog_model_at_v1(
        abi_version: i64,
        provider: i64,
        index: i64,
        output_address: u64,
        output_capacity: i64,
        records_address: u64,
        record_count: i64,
        written_address: u64,
    ) -> i64;

    fn prodex_external_catalog_model_find_exact_v1(
        abi_version: i64,
        provider: i64,
        address: u64,
        length: i64,
    ) -> i64;

    fn prodex_deepseek_catalog_model_count_v1(abi_version: i64) -> i64;

    fn prodex_deepseek_catalog_model_at_v1(
        abi_version: i64,
        index: i64,
        output_address: u64,
        output_capacity: i64,
        records_address: u64,
        record_count: i64,
        written_address: u64,
    ) -> i64;

    fn prodex_deepseek_catalog_model_find_v1(abi_version: i64, address: u64, length: i64) -> i64;

}

fn signed_len(value: &str) -> Result<i64, MojoError> {
    i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)
}

fn status(status: i64) -> Result<(), MojoError> {
    match status {
        0 => Ok(()),
        1 => Err(MojoError::InvalidInput),
        3 => Err(MojoError::Capacity),
        4 => Err(MojoError::AbiMismatch),
        _ => Err(MojoError::InvalidOutput),
    }
}

fn token_class<T: Copy>(value: &str, tokens: &[(&str, T)]) -> Option<T> {
    tokens
        .iter()
        .find_map(|&(token, class)| value.eq_ignore_ascii_case(token).then_some(class))
}

pub fn external_provider_alias(
    value: &str,
) -> Result<Option<ExternalProviderAliasPlan>, MojoError> {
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
) -> Result<Option<RuntimeExternalProviderClass>, MojoError> {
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
) -> Result<Option<ProfileImportSourceClass>, MojoError> {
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
) -> Result<bool, MojoError> {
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

fn external_catalog_record(output: &[u8], record: &[i64]) -> Result<String, MojoError> {
    let [start, length] = <[i64; 2]>::try_from(record).map_err(|_| MojoError::InvalidOutput)?;
    let start = usize::try_from(start).map_err(|_| MojoError::InvalidOutput)?;
    let length = usize::try_from(length).map_err(|_| MojoError::InvalidOutput)?;
    let end = start.checked_add(length).ok_or(MojoError::InvalidOutput)?;
    let bytes = output.get(start..end).ok_or(MojoError::InvalidOutput)?;
    String::from_utf8(bytes.to_vec()).map_err(|_| MojoError::InvalidOutput)
}

pub fn external_catalog_static_model_count(
    provider: ExternalCatalogProviderClass,
) -> Result<usize, MojoError> {
    let count = unsafe { prodex_external_catalog_model_count_v1(ABI_VERSION, provider as i64) };
    usize::try_from(count).map_err(|_| MojoError::InvalidOutput)
}

pub fn external_catalog_static_model(
    provider: ExternalCatalogProviderClass,
    index: usize,
) -> Result<ExternalCatalogStaticModel, MojoError> {
    const RECORDS: usize = 3;
    const OUTPUT_CAPACITY: usize = 1024;
    let mut output = vec![0_u8; OUTPUT_CAPACITY];
    let mut records = [-1_i64; RECORDS * 2];
    let mut written = -1_i64;
    status(unsafe {
        prodex_external_catalog_model_at_v1(
            ABI_VERSION,
            provider as i64,
            i64::try_from(index).map_err(|_| MojoError::InvalidInput)?,
            output.as_mut_ptr() as usize as u64,
            i64::try_from(output.len()).map_err(|_| MojoError::InvalidInput)?,
            records.as_mut_ptr() as usize as u64,
            i64::try_from(RECORDS).map_err(|_| MojoError::InvalidInput)?,
            (&mut written as *mut i64) as usize as u64,
        )
    })?;
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > output.len() {
        return Err(MojoError::InvalidOutput);
    }
    output.truncate(written);
    Ok(ExternalCatalogStaticModel {
        slug: external_catalog_record(&output, &records[0..2])?,
        display_name: external_catalog_record(&output, &records[2..4])?,
        description: external_catalog_record(&output, &records[4..6])?,
    })
}

pub fn external_catalog_static_models(
    provider: ExternalCatalogProviderClass,
) -> Result<Vec<ExternalCatalogStaticModel>, MojoError> {
    let count = external_catalog_static_model_count(provider)?;
    (0..count)
        .map(|index| external_catalog_static_model(provider, index))
        .collect()
}

pub fn external_catalog_model_find_exact(
    provider: ExternalCatalogProviderClass,
    model: &str,
) -> Result<Option<usize>, MojoError> {
    let index = unsafe {
        prodex_external_catalog_model_find_exact_v1(
            ABI_VERSION,
            provider as i64,
            model.as_ptr() as usize as u64,
            signed_len(model)?,
        )
    };
    match index {
        -1 => Ok(None),
        -2 => Err(MojoError::InvalidInput),
        value if value >= 0 => Ok(Some(
            usize::try_from(value).map_err(|_| MojoError::InvalidOutput)?,
        )),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn external_catalog_model_metadata(
    provider: ExternalCatalogProviderClass,
    model: &str,
) -> Result<Option<ExternalCatalogStaticModel>, MojoError> {
    external_catalog_model_find_exact(provider, model)?
        .map(|index| external_catalog_static_model(provider, index))
        .transpose()
}

pub fn deepseek_catalog_static_model_count() -> Result<usize, MojoError> {
    let count = unsafe { prodex_deepseek_catalog_model_count_v1(ABI_VERSION) };
    usize::try_from(count).map_err(|_| MojoError::InvalidOutput)
}

pub fn deepseek_catalog_static_model(
    index: usize,
) -> Result<ExternalCatalogStaticModel, MojoError> {
    const RECORDS: usize = 3;
    const OUTPUT_CAPACITY: usize = 1024;
    let mut output = vec![0_u8; OUTPUT_CAPACITY];
    let mut records = [-1_i64; RECORDS * 2];
    let mut written = -1_i64;
    status(unsafe {
        prodex_deepseek_catalog_model_at_v1(
            ABI_VERSION,
            i64::try_from(index).map_err(|_| MojoError::InvalidInput)?,
            output.as_mut_ptr() as usize as u64,
            i64::try_from(output.len()).map_err(|_| MojoError::InvalidInput)?,
            records.as_mut_ptr() as usize as u64,
            i64::try_from(RECORDS).map_err(|_| MojoError::InvalidInput)?,
            (&mut written as *mut i64) as usize as u64,
        )
    })?;
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > output.len() {
        return Err(MojoError::InvalidOutput);
    }
    output.truncate(written);
    Ok(ExternalCatalogStaticModel {
        slug: external_catalog_record(&output, &records[0..2])?,
        display_name: external_catalog_record(&output, &records[2..4])?,
        description: external_catalog_record(&output, &records[4..6])?,
    })
}

pub fn deepseek_catalog_static_models() -> Result<Vec<ExternalCatalogStaticModel>, MojoError> {
    let count = deepseek_catalog_static_model_count()?;
    (0..count).map(deepseek_catalog_static_model).collect()
}

pub fn deepseek_catalog_model_metadata(
    model: &str,
) -> Result<Option<ExternalCatalogStaticModel>, MojoError> {
    let index = unsafe {
        prodex_deepseek_catalog_model_find_v1(
            ABI_VERSION,
            model.as_ptr() as usize as u64,
            signed_len(model)?,
        )
    };
    match index {
        -1 => Ok(None),
        -2 => Err(MojoError::InvalidInput),
        value if value >= 0 => deepseek_catalog_static_model(
            usize::try_from(value).map_err(|_| MojoError::InvalidOutput)?,
        )
        .map(Some),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn runtime_model_provider_class(
    value: &str,
) -> Result<Option<RuntimeModelProviderClass>, MojoError> {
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

pub fn runtime_bool_token(value: &str) -> Result<Option<bool>, MojoError> {
    Ok(crate::provider_boolean_token::classify_boolean_token(value))
}

pub fn runtime_ci_truth_token(value: &str) -> Result<bool, MojoError> {
    Ok(["1", "true", "yes"]
        .iter()
        .any(|token| value.eq_ignore_ascii_case(token)))
}

pub fn runtime_deepseek_web_search_token(
    value: &str,
) -> Result<Option<RuntimeDeepSeekWebSearchToken>, MojoError> {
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

pub fn toml_string_literal(value: &str) -> Result<String, MojoError> {
    let capacity = value
        .len()
        .checked_mul(2)
        .and_then(|length| length.checked_add(2))
        .filter(|&length| i64::try_from(length).is_ok())
        .ok_or(MojoError::InvalidInput)?;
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
    let issue = match catalog_unsigned_value(value).map_err(ExternalProviderConfigError::Mojo)? {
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
) -> Result<ExternalProviderNumericConfig, MojoError> {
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

pub fn provider_config_entries(input: ProviderConfigInput<'_>) -> Result<Vec<String>, MojoError> {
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
