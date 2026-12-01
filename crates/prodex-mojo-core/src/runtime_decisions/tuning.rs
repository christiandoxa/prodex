const RUNTIME_SCALAR_CONFIG_ABI_VERSION: i64 = 1;
const RUNTIME_SCALAR_CONFIG_LOG_FORMAT: i64 = 0;
const RUNTIME_SCALAR_CONFIG_PROXY_PRESET: i64 = 1;
const RUNTIME_SCALAR_CONFIG_WEB_SEARCH: i64 = 2;
const RUNTIME_SCALAR_CONFIG_CLOCK_SOURCE: i64 = 3;
const RUNTIME_SCALAR_CONFIG_OPENAI_PROVIDER: i64 = 4;
const RUNTIME_SCALAR_CONFIG_LOG_RECORDING: i64 = 5;

#[path = "runtime_config_scalar.rs"]
mod runtime_config_scalar;
pub use self::runtime_config_scalar::{
    RuntimeConfigScalarInput, RuntimeConfigScalarStatus, runtime_config_scalar_bool,
    runtime_config_scalar_compat_bool_default_true, runtime_config_scalar_compat_flag,
    runtime_config_scalar_compat_u64, runtime_config_scalar_positive_i64,
    runtime_config_scalar_positive_u64, runtime_config_scalar_unsigned,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeLogFormatClass {
    Text,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeProxyPresetClass {
    Low,
    Default,
    ManyTerminals,
    Aggressive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeWebSearchModeClass {
    Disabled,
    Cached,
    Indexed,
    Live,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeClockSourceClass {
    System,
    External,
}

unsafe extern "C" {
    fn prodex_runtime_scalar_config_policy_v1(
        abi_version: i64,
        operation: i64,
        address: u64,
        length: i64,
    ) -> i64;
}

fn runtime_scalar_config_policy(operation: i64, value: &str) -> Result<i64, crate::MojoError> {
    let length = i64::try_from(value.len()).map_err(|_| crate::MojoError::InvalidInput)?;
    let result = unsafe {
        prodex_runtime_scalar_config_policy_v1(
            RUNTIME_SCALAR_CONFIG_ABI_VERSION,
            operation,
            value.as_ptr() as usize as u64,
            length,
        )
    };
    match result {
        -3 => Err(crate::MojoError::AbiMismatch),
        -2 => Err(crate::MojoError::InvalidInput),
        value => Ok(value),
    }
}

pub fn runtime_log_recording_enabled_value(value: &str) -> Result<bool, crate::MojoError> {
    match runtime_scalar_config_policy(RUNTIME_SCALAR_CONFIG_LOG_RECORDING, value)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(crate::MojoError::InvalidOutput),
    }
}

pub fn runtime_log_format_class(
    value: &str,
) -> Result<Option<RuntimeLogFormatClass>, crate::MojoError> {
    Ok(
        match runtime_scalar_config_policy(RUNTIME_SCALAR_CONFIG_LOG_FORMAT, value)? {
            -1 => None,
            0 => Some(RuntimeLogFormatClass::Text),
            1 => Some(RuntimeLogFormatClass::Json),
            _ => return Err(crate::MojoError::InvalidOutput),
        },
    )
}

pub fn runtime_proxy_preset_class(
    value: &str,
) -> Result<Option<RuntimeProxyPresetClass>, crate::MojoError> {
    Ok(
        match runtime_scalar_config_policy(RUNTIME_SCALAR_CONFIG_PROXY_PRESET, value)? {
            -1 => None,
            0 => Some(RuntimeProxyPresetClass::Low),
            1 => Some(RuntimeProxyPresetClass::Default),
            2 => Some(RuntimeProxyPresetClass::ManyTerminals),
            3 => Some(RuntimeProxyPresetClass::Aggressive),
            _ => return Err(crate::MojoError::InvalidOutput),
        },
    )
}

pub fn runtime_web_search_mode_class(
    value: &str,
) -> Result<Option<RuntimeWebSearchModeClass>, crate::MojoError> {
    Ok(
        match runtime_scalar_config_policy(RUNTIME_SCALAR_CONFIG_WEB_SEARCH, value)? {
            -1 => None,
            0 => Some(RuntimeWebSearchModeClass::Disabled),
            1 => Some(RuntimeWebSearchModeClass::Cached),
            2 => Some(RuntimeWebSearchModeClass::Indexed),
            3 => Some(RuntimeWebSearchModeClass::Live),
            _ => return Err(crate::MojoError::InvalidOutput),
        },
    )
}

pub fn runtime_clock_source_class(
    value: &str,
) -> Result<Option<RuntimeClockSourceClass>, crate::MojoError> {
    Ok(
        match runtime_scalar_config_policy(RUNTIME_SCALAR_CONFIG_CLOCK_SOURCE, value)? {
            -1 => None,
            0 => Some(RuntimeClockSourceClass::System),
            1 => Some(RuntimeClockSourceClass::External),
            _ => return Err(crate::MojoError::InvalidOutput),
        },
    )
}

pub fn runtime_model_provider_is_openai(value: &str) -> Result<bool, crate::MojoError> {
    match runtime_scalar_config_policy(RUNTIME_SCALAR_CONFIG_OPENAI_PROVIDER, value)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(crate::MojoError::InvalidOutput),
    }
}

#[cfg(test)]
mod scalar_config_tests {
    use super::*;

    #[test]
    fn runtime_scalar_config_policy_preserves_caller_whitespace_contracts() {
        assert_eq!(
            runtime_log_format_class("\u{2003}JSON\u{2003}").unwrap(),
            Some(RuntimeLogFormatClass::Json)
        );
        assert_eq!(
            runtime_proxy_preset_class("Many_Terminals").unwrap(),
            Some(RuntimeProxyPresetClass::ManyTerminals)
        );
        assert_eq!(
            runtime_proxy_preset_class(" many-terminals ").unwrap(),
            None
        );
        assert_eq!(
            runtime_web_search_mode_class("LiVe").unwrap(),
            Some(RuntimeWebSearchModeClass::Live)
        );
        assert_eq!(runtime_web_search_mode_class(" live ").unwrap(), None);
        assert_eq!(
            runtime_clock_source_class("ExTeRnAl").unwrap(),
            Some(RuntimeClockSourceClass::External)
        );
        assert_eq!(runtime_clock_source_class(" external ").unwrap(), None);
        assert!(runtime_model_provider_is_openai("OPENAI").unwrap());
        assert!(!runtime_model_provider_is_openai(" openai ").unwrap());
        for enabled in ["1", "TRUE", " yes ", "On"] {
            assert!(
                runtime_log_recording_enabled_value(enabled).unwrap(),
                "{enabled}"
            );
        }
        for disabled in ["", "0", "false", "off", "enabled", " yes please "] {
            assert!(
                !runtime_log_recording_enabled_value(disabled).unwrap(),
                "{disabled}"
            );
        }
    }
}
