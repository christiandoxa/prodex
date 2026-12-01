use crate::MojoError;
mod catalog_unsigned;
pub use catalog_unsigned::{CatalogUnsignedPlan, catalog_unsigned_value};

const ABI_VERSION: i64 = 1;
const CONFIG_RECORDS: usize = 14;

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

    fn prodex_super_toml_string_v1(
        abi_version: i64,
        address: u64,
        length: i64,
        output_address: u64,
        output_capacity: i64,
        written_address: u64,
    ) -> i64;

    fn prodex_super_provider_config_v1(
        abi_version: i64,
        provider_id_address: u64,
        provider_id_length: i64,
        provider_name_address: u64,
        provider_name_length: i64,
        base_url_address: u64,
        base_url_length: i64,
        model_address: u64,
        model_length: i64,
        web_search_address: u64,
        web_search_length: i64,
        context_window: u64,
        auto_compact_token_limit: u64,
        image_generation: i64,
        output_address: u64,
        output_capacity: i64,
        records_address: u64,
        record_count: i64,
        written_address: u64,
    ) -> i64;

    fn prodex_external_provider_numeric_config_v1(
        abi_version: i64,
        context_address: u64,
        context_length: i64,
        context_present: i64,
        default_context_window: u64,
        compact_address: u64,
        compact_length: i64,
        compact_present: i64,
        default_auto_compact_token_limit: u64,
        output_address: u64,
    ) -> i64;

    fn prodex_external_provider_token_limits_v1(
        abi_version: i64,
        is_copilot: i64,
        default_context_window: u64,
        default_auto_compact_token_limit: u64,
        context_window: u64,
        context_present: i64,
        auto_compact_token_limit: u64,
        auto_compact_present: i64,
        output_address: u64,
    ) -> i64;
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
        .and_then(|value| value.checked_add(2))
        .ok_or(MojoError::InvalidInput)?
        .max(2);
    let mut output = vec![0_u8; capacity];
    let mut written = 0_i64;
    status(unsafe {
        prodex_super_toml_string_v1(
            ABI_VERSION,
            value.as_ptr() as usize as u64,
            signed_len(value)?,
            output.as_mut_ptr() as usize as u64,
            i64::try_from(output.len()).map_err(|_| MojoError::InvalidInput)?,
            (&mut written as *mut i64) as usize as u64,
        )
    })?;
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    String::from_utf8(
        output
            .get(..written)
            .ok_or(MojoError::InvalidOutput)?
            .to_vec(),
    )
    .map_err(|_| MojoError::InvalidOutput)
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

fn external_provider_optional_text_parts(
    value: Option<&str>,
) -> Result<(u64, i64, i64), MojoError> {
    let Some(value) = value else {
        return Ok((0, 0, 0));
    };
    Ok((value.as_ptr() as usize as u64, signed_len(value)?, 1))
}

/// Validates configured limits and clamps compacting below the context window.
pub fn external_provider_numeric_config(
    context_window: Option<&str>,
    default_context_window: u64,
    auto_compact_token_limit: Option<&str>,
    default_auto_compact_token_limit: u64,
) -> Result<ExternalProviderNumericConfig, ExternalProviderConfigError> {
    let (context_address, context_length, context_present) =
        external_provider_optional_text_parts(context_window)
            .map_err(ExternalProviderConfigError::Mojo)?;
    let (compact_address, compact_length, compact_present) =
        external_provider_optional_text_parts(auto_compact_token_limit)
            .map_err(ExternalProviderConfigError::Mojo)?;
    let mut output = [0_u64; 2];
    let status = unsafe {
        prodex_external_provider_numeric_config_v1(
            ABI_VERSION,
            context_address,
            context_length,
            context_present,
            default_context_window,
            compact_address,
            compact_length,
            compact_present,
            default_auto_compact_token_limit,
            output.as_mut_ptr() as usize as u64,
        )
    };
    let issue = |field, issue| ExternalProviderConfigError::InvalidValue { field, issue };
    match status {
        0 => Ok(ExternalProviderNumericConfig {
            context_window: output[0],
            auto_compact_token_limit: output[1],
        }),
        11 => Err(issue(
            ExternalProviderNumericField::ContextWindow,
            ExternalProviderNumericIssue::Empty,
        )),
        12 => Err(issue(
            ExternalProviderNumericField::ContextWindow,
            ExternalProviderNumericIssue::Whitespace,
        )),
        13 => Err(issue(
            ExternalProviderNumericField::ContextWindow,
            ExternalProviderNumericIssue::InvalidUnsignedInteger,
        )),
        14 => Err(issue(
            ExternalProviderNumericField::ContextWindow,
            ExternalProviderNumericIssue::MustBeGreaterThanOne,
        )),
        21 => Err(issue(
            ExternalProviderNumericField::AutoCompactTokenLimit,
            ExternalProviderNumericIssue::Empty,
        )),
        22 => Err(issue(
            ExternalProviderNumericField::AutoCompactTokenLimit,
            ExternalProviderNumericIssue::Whitespace,
        )),
        23 => Err(issue(
            ExternalProviderNumericField::AutoCompactTokenLimit,
            ExternalProviderNumericIssue::InvalidUnsignedInteger,
        )),
        24 => Err(issue(
            ExternalProviderNumericField::AutoCompactTokenLimit,
            ExternalProviderNumericIssue::MustBeGreaterThanOne,
        )),
        1 => Err(ExternalProviderConfigError::Mojo(MojoError::InvalidInput)),
        4 => Err(ExternalProviderConfigError::Mojo(MojoError::AbiMismatch)),
        _ => Err(ExternalProviderConfigError::Mojo(MojoError::InvalidOutput)),
    }
}

/// Applies provider defaults and explicit context/compact limits through the
/// Mojo-owned Super provider policy. The caller resolves any model catalog
/// override before passing `default_context_window`.
pub fn external_provider_token_limits(
    is_copilot: bool,
    default_context_window: u64,
    default_auto_compact_token_limit: u64,
    context_window: Option<u64>,
    auto_compact_token_limit: Option<u64>,
) -> Result<ExternalProviderNumericConfig, MojoError> {
    let (context_window, context_present) = context_window.map_or((0, 0), |value| (value, 1));
    let (auto_compact_token_limit, auto_compact_present) =
        auto_compact_token_limit.map_or((0, 0), |value| (value, 1));
    let mut output = [0_u64; 2];
    let status = unsafe {
        prodex_external_provider_token_limits_v1(
            ABI_VERSION,
            i64::from(is_copilot),
            default_context_window,
            default_auto_compact_token_limit,
            context_window,
            context_present,
            auto_compact_token_limit,
            auto_compact_present,
            output.as_mut_ptr() as usize as u64,
        )
    };
    match status {
        0 => Ok(ExternalProviderNumericConfig {
            context_window: output[0],
            auto_compact_token_limit: output[1],
        }),
        1 => Err(MojoError::InvalidInput),
        4 => Err(MojoError::AbiMismatch),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn provider_config_entries(input: ProviderConfigInput<'_>) -> Result<Vec<String>, MojoError> {
    let capacity = input
        .provider_id
        .len()
        .checked_mul(7)
        .and_then(|value| {
            input
                .provider_name
                .len()
                .checked_add(input.base_url.len())
                .and_then(|sum| sum.checked_add(input.model.len()))
                .and_then(|sum| sum.checked_add(input.web_search.len()))
                .and_then(|sum| sum.checked_mul(2))
                .and_then(|dynamic| value.checked_add(dynamic))
        })
        .and_then(|value| value.checked_add(2048))
        .ok_or(MojoError::InvalidInput)?
        .max(2048);

    let mut output = vec![0_u8; capacity];
    let mut records = [-1_i64; CONFIG_RECORDS * 2];
    let mut written = 0_i64;
    status(unsafe {
        prodex_super_provider_config_v1(
            ABI_VERSION,
            input.provider_id.as_ptr() as usize as u64,
            signed_len(input.provider_id)?,
            input.provider_name.as_ptr() as usize as u64,
            signed_len(input.provider_name)?,
            input.base_url.as_ptr() as usize as u64,
            signed_len(input.base_url)?,
            input.model.as_ptr() as usize as u64,
            signed_len(input.model)?,
            input.web_search.as_ptr() as usize as u64,
            signed_len(input.web_search)?,
            u64::try_from(input.context_window).map_err(|_| MojoError::InvalidInput)?,
            u64::try_from(input.auto_compact_token_limit).map_err(|_| MojoError::InvalidInput)?,
            i64::from(input.image_generation),
            output.as_mut_ptr() as usize as u64,
            i64::try_from(output.len()).map_err(|_| MojoError::InvalidInput)?,
            records.as_mut_ptr() as usize as u64,
            CONFIG_RECORDS as i64,
            (&mut written as *mut i64) as usize as u64,
        )
    })?;

    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > output.len() {
        return Err(MojoError::InvalidOutput);
    }
    records
        .as_chunks::<2>()
        .0
        .iter()
        .map(|record| {
            let offset = usize::try_from(record[0]).map_err(|_| MojoError::InvalidOutput)?;
            let length = usize::try_from(record[1]).map_err(|_| MojoError::InvalidOutput)?;
            let end = offset
                .checked_add(length)
                .filter(|end| *end <= written)
                .ok_or(MojoError::InvalidOutput)?;
            String::from_utf8(output[offset..end].to_vec()).map_err(|_| MojoError::InvalidOutput)
        })
        .collect()
}

#[cfg(test)]
#[path = "super_provider_config/tests.rs"]
mod tests;
