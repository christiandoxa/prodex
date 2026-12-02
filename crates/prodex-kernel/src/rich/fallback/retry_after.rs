use crate::KernelError;

pub const RUNTIME_RETRY_AFTER_TEXT_HEADER: i64 = 0;
pub const RUNTIME_RETRY_AFTER_TEXT_MESSAGE: i64 = 1;
pub const RUNTIME_RETRY_AFTER_MODE_HEADER_SECONDS: i64 = 0;
pub const RUNTIME_RETRY_AFTER_MODE_DURATION_MILLIS: i64 = 1;
pub const RUNTIME_RETRY_AFTER_MODE_DURATION_SECONDS: i64 = 2;
const RUNTIME_RETRY_AFTER_CAP_MILLIS: i64 = 300_000;

pub const RATE_LIMIT_HEADER_CLASS_NONE: i64 = 0;
pub const RATE_LIMIT_HEADER_CLASS_RATE: i64 = 1;
pub const RATE_LIMIT_HEADER_CLASS_QUOTA: i64 = 2;

pub fn rate_limit_header_nonempty(value: &str) -> Result<bool, KernelError> {
    Ok(!value.trim().is_empty())
}

pub fn rate_limit_header_class(value: &str) -> Result<i64, KernelError> {
    Ok(match value.trim().to_ascii_lowercase().as_str() {
        "rate_limit_reached" => RATE_LIMIT_HEADER_CLASS_RATE,
        "workspace_owner_credits_depleted"
        | "workspace_member_credits_depleted"
        | "workspace_owner_usage_limit_reached"
        | "workspace_member_usage_limit_reached" => RATE_LIMIT_HEADER_CLASS_QUOTA,
        _ => RATE_LIMIT_HEADER_CLASS_NONE,
    })
}

pub fn runtime_retry_after_text_millis(mode: i64, text: &str) -> Result<Option<u64>, KernelError> {
    const MARKER: &str = "try again in";
    let (number, mode) = match mode {
        RUNTIME_RETRY_AFTER_TEXT_HEADER => (text.trim(), RUNTIME_RETRY_AFTER_MODE_HEADER_SECONDS),
        RUNTIME_RETRY_AFTER_TEXT_MESSAGE => {
            let Some(offset) = text
                .as_bytes()
                .windows(MARKER.len())
                .position(|window| window.eq_ignore_ascii_case(MARKER.as_bytes()))
            else {
                return Ok(None);
            };
            let rest = text[offset + MARKER.len()..].trim_start();
            let length = rest
                .bytes()
                .take_while(|byte| byte.is_ascii_digit() || *byte == b'.')
                .count();
            let (number, suffix) = rest.split_at(length);
            let suffix = suffix.trim_start().as_bytes();
            let mode = if suffix
                .get(..2)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"ms"))
            {
                RUNTIME_RETRY_AFTER_MODE_DURATION_MILLIS
            } else if suffix
                .first()
                .is_some_and(|byte| byte.eq_ignore_ascii_case(&b's'))
            {
                RUNTIME_RETRY_AFTER_MODE_DURATION_SECONDS
            } else {
                return Ok(None);
            };
            (number, mode)
        }
        _ => return Err(KernelError::InvalidInput),
    };
    if number.is_empty() {
        return Ok(None);
    }
    runtime_retry_after_millis(mode, number)
}

pub fn runtime_retry_after_millis(mode: i64, number: &str) -> Result<Option<u64>, KernelError> {
    if !(0..=2).contains(&mode) || number.is_empty() {
        return Err(KernelError::InvalidInput);
    }
    let (whole, fraction) = match number.split_once('.') {
        Some(_) if mode == RUNTIME_RETRY_AFTER_MODE_HEADER_SECONDS => return Ok(None),
        Some(parts) => parts,
        None => (number, ""),
    };
    if !whole
        .bytes()
        .chain(fraction.bytes())
        .all(|digit| digit.is_ascii_digit())
    {
        return Ok(None);
    }
    let Ok(whole) = whole.parse::<u128>() else {
        return Ok(None);
    };
    let millis = match mode {
        RUNTIME_RETRY_AFTER_MODE_HEADER_SECONDS => {
            if whole > u128::from(u64::MAX) {
                return Ok(None);
            }
            Some(whole * 1_000)
        }
        RUNTIME_RETRY_AFTER_MODE_DURATION_MILLIS => {
            whole.checked_add(u128::from(fraction.bytes().any(|digit| digit != b'0')))
        }
        RUNTIME_RETRY_AFTER_MODE_DURATION_SECONDS => {
            let mut digits = fraction.bytes();
            let millis = (0..3).fold(0_u128, |n, _| {
                n * 10 + u128::from(digits.next().unwrap_or(b'0') - b'0')
            }) + u128::from(digits.any(|digit| digit != b'0'));
            whole
                .checked_mul(1_000)
                .and_then(|whole| whole.checked_add(millis))
        }
        _ => return Err(KernelError::InvalidInput),
    };
    Ok(millis
        .filter(|&value| value > 0)
        .map(|value| value.min(RUNTIME_RETRY_AFTER_CAP_MILLIS as u128) as u64))
}

#[cfg(test)]
#[path = "rate_limit_header_presence_tests.rs"]
mod header_tests;
#[cfg(test)]
#[path = "retry_after_text_tests.rs"]
mod text_tests;
