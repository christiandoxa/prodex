use crate::KernelError;

/// A borrowed environment value or its host-observed absence/decoding state.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RuntimeConfigScalarInput<'a> {
    Absent,
    InvalidUnicode,
    Text(&'a str),
}

impl<'a> RuntimeConfigScalarInput<'a> {
    pub const fn absent() -> Self {
        Self::Absent
    }

    pub const fn utf8(value: &'a str) -> Self {
        Self::Text(value)
    }

    pub const fn invalid_unicode() -> Self {
        Self::InvalidUnicode
    }

    fn strict_text(self) -> Result<&'a str, RuntimeConfigScalarStatus> {
        use RuntimeConfigScalarStatus as Status;
        match self {
            Self::Absent => Err(Status::Missing),
            Self::InvalidUnicode => Err(Status::InvalidUnicode),
            Self::Text("") => Err(Status::Empty),
            Self::Text(value) if value.chars().any(char::is_whitespace) => Err(Status::Whitespace),
            Self::Text(value) => Ok(value),
        }
    }
}

/// Selection or fallback reason for a runtime configuration value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeConfigScalarStatus {
    Selected,
    Missing,
    InvalidUnicode,
    Empty,
    Whitespace,
    UnsignedInteger,
    NotPositive,
    PositiveInteger,
    InvalidBool,
    CompatibilityDefault,
}

pub(super) fn boolean_value(value: &str) -> Option<bool> {
    if ["1", "true", "yes", "on"]
        .iter()
        .any(|token| value.eq_ignore_ascii_case(token))
    {
        Some(true)
    } else if ["0", "false", "no", "off"]
        .iter()
        .any(|token| value.eq_ignore_ascii_case(token))
    {
        Some(false)
    } else {
        None
    }
}

fn selected_or_fallback<T>(
    parsed: Result<T, RuntimeConfigScalarStatus>,
    fallback: T,
) -> (T, RuntimeConfigScalarStatus) {
    match parsed {
        Ok(selected) => (selected, RuntimeConfigScalarStatus::Selected),
        Err(reason) => (fallback, reason),
    }
}

pub fn runtime_config_scalar_positive_u64(
    input: RuntimeConfigScalarInput<'_>,
    policy: Option<u64>,
    default: u64,
    minimum: u64,
    maximum: u64,
) -> Result<(u64, RuntimeConfigScalarStatus), KernelError> {
    use RuntimeConfigScalarStatus as Status;
    if minimum > maximum {
        return Err(KernelError::InvalidInput);
    }
    let fallback = policy
        .filter(|n| *n > 0)
        .unwrap_or(default)
        .clamp(minimum, maximum);
    let parsed = input
        .strict_text()
        .and_then(|text| match text.parse::<u64>() {
            Ok(0) => Err(Status::NotPositive),
            Ok(n) => Ok(n.clamp(minimum, maximum)),
            Err(_) => Err(Status::UnsignedInteger),
        });
    Ok(selected_or_fallback(parsed, fallback))
}

pub fn runtime_config_scalar_unsigned(
    input: RuntimeConfigScalarInput<'_>,
    policy: Option<u64>,
    default: u64,
    maximum: u64,
) -> Result<(u64, RuntimeConfigScalarStatus), KernelError> {
    use RuntimeConfigScalarStatus as Status;
    let fallback = policy.unwrap_or(default).min(maximum);
    let parsed = input
        .strict_text()
        .and_then(|text| match text.parse::<u64>() {
            Ok(n) if n <= maximum => Ok(n),
            _ => Err(Status::UnsignedInteger),
        });
    Ok(selected_or_fallback(parsed, fallback))
}

pub fn runtime_config_scalar_positive_i64(
    input: RuntimeConfigScalarInput<'_>,
    policy: Option<i64>,
    default: i64,
    minimum: i64,
    maximum: i64,
) -> Result<(i64, RuntimeConfigScalarStatus), KernelError> {
    use RuntimeConfigScalarStatus as Status;
    if minimum > maximum {
        return Err(KernelError::InvalidInput);
    }
    let fallback = policy
        .filter(|n| *n > 0)
        .unwrap_or(default)
        .clamp(minimum, maximum);
    let parsed = input
        .strict_text()
        .and_then(|text| match text.parse::<i64>() {
            Ok(n) if n > 0 => Ok(n.clamp(minimum, maximum)),
            Ok(_) => Err(Status::NotPositive),
            Err(_) => Err(Status::PositiveInteger),
        });
    Ok(selected_or_fallback(parsed, fallback))
}

pub fn runtime_config_scalar_bool(
    input: RuntimeConfigScalarInput<'_>,
    default: bool,
) -> Result<(bool, RuntimeConfigScalarStatus), KernelError> {
    let parsed = input
        .strict_text()
        .and_then(|text| boolean_value(text).ok_or(RuntimeConfigScalarStatus::InvalidBool));
    Ok(selected_or_fallback(parsed, default))
}

pub fn runtime_config_scalar_compat_u64(
    input: RuntimeConfigScalarInput<'_>,
    fallback: u64,
    trim: bool,
    allow_zero: bool,
    maximum: u64,
) -> Result<(u64, RuntimeConfigScalarStatus), KernelError> {
    use RuntimeConfigScalarStatus as Status;
    let fallback = fallback.min(maximum);
    Ok(match input {
        RuntimeConfigScalarInput::Absent => (fallback, Status::Missing),
        RuntimeConfigScalarInput::InvalidUnicode => (fallback, Status::CompatibilityDefault),
        RuntimeConfigScalarInput::Text(text) => {
            let text = if trim { text.trim() } else { text };
            match text.parse::<u64>() {
                Ok(0) if !allow_zero => (fallback, Status::CompatibilityDefault),
                Ok(n) if n > maximum => (maximum, Status::CompatibilityDefault),
                Ok(n) => (n, Status::Selected),
                Err(_) => (fallback, Status::CompatibilityDefault),
            }
        }
    })
}

pub fn runtime_config_scalar_compat_flag(
    input: RuntimeConfigScalarInput<'_>,
) -> Result<bool, KernelError> {
    Ok(
        matches!(input, RuntimeConfigScalarInput::Text(text) if boolean_value(text.trim()) == Some(true)),
    )
}

/// Parse Gemini's compatibility boolean, whose unknown values stay enabled.
pub fn runtime_config_scalar_compat_bool_default_true(
    input: RuntimeConfigScalarInput<'_>,
) -> Result<(bool, RuntimeConfigScalarStatus), KernelError> {
    use RuntimeConfigScalarStatus as Status;
    Ok(match input {
        RuntimeConfigScalarInput::Absent => (true, Status::Missing),
        RuntimeConfigScalarInput::InvalidUnicode => (true, Status::CompatibilityDefault),
        RuntimeConfigScalarInput::Text(text) => {
            (boolean_value(text.trim()).unwrap_or(true), Status::Selected)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_configuration_keeps_validation_and_fallback_order() {
        use RuntimeConfigScalarStatus as Status;
        let text = RuntimeConfigScalarInput::utf8;
        assert_eq!(
            runtime_config_scalar_positive_u64(text("0"), Some(5), 3, 1, 9),
            Ok((5, Status::NotPositive))
        );
        assert_eq!(
            runtime_config_scalar_positive_u64(text("8\u{2003}"), Some(0), 3, 1, 9),
            Ok((3, Status::Whitespace))
        );
        assert_eq!(
            runtime_config_scalar_positive_u64(text("8"), None, 3, 9, 1),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            runtime_config_scalar_unsigned(text("17"), Some(5), 3, 9),
            Ok((5, Status::UnsignedInteger))
        );
        assert_eq!(
            runtime_config_scalar_positive_i64(text("-9223372036854775808"), Some(5), 3, 1, 9),
            Ok((5, Status::NotPositive))
        );
        assert_eq!(
            runtime_config_scalar_compat_u64(text("17"), 3, false, false, 9),
            Ok((9, Status::CompatibilityDefault))
        );
    }
}
