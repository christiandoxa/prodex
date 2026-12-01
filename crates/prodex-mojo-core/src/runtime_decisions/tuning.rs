#[path = "scalar_config.rs"]
mod scalar_config;
pub use self::scalar_config::{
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

fn classify<T, const COUNT: usize>(value: &str, choices: [(&str, T); COUNT]) -> Option<T> {
    choices
        .into_iter()
        .find_map(|(name, class)| value.eq_ignore_ascii_case(name).then_some(class))
}

pub fn runtime_log_recording_enabled_value(value: &str) -> Result<bool, crate::MojoError> {
    Ok(scalar_config::boolean_value(value.trim()) == Some(true))
}

pub fn runtime_log_format_class(
    value: &str,
) -> Result<Option<RuntimeLogFormatClass>, crate::MojoError> {
    use RuntimeLogFormatClass as Class;
    Ok(classify(
        value.trim(),
        [("text", Class::Text), ("json", Class::Json)],
    ))
}

pub fn runtime_proxy_preset_class(
    value: &str,
) -> Result<Option<RuntimeProxyPresetClass>, crate::MojoError> {
    use RuntimeProxyPresetClass as Class;
    Ok(classify(
        value,
        [
            ("low", Class::Low),
            ("default", Class::Default),
            ("many-terminals", Class::ManyTerminals),
            ("many_terminals", Class::ManyTerminals),
            ("aggressive", Class::Aggressive),
        ],
    ))
}

pub fn runtime_web_search_mode_class(
    value: &str,
) -> Result<Option<RuntimeWebSearchModeClass>, crate::MojoError> {
    use RuntimeWebSearchModeClass as Class;
    Ok(classify(
        value,
        [
            ("disabled", Class::Disabled),
            ("cached", Class::Cached),
            ("indexed", Class::Indexed),
            ("live", Class::Live),
        ],
    ))
}

pub fn runtime_clock_source_class(
    value: &str,
) -> Result<Option<RuntimeClockSourceClass>, crate::MojoError> {
    use RuntimeClockSourceClass as Class;
    Ok(classify(
        value,
        [("system", Class::System), ("external", Class::External)],
    ))
}

pub fn runtime_model_provider_is_openai(value: &str) -> Result<bool, crate::MojoError> {
    Ok(value.eq_ignore_ascii_case("openai"))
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
