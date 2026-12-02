//! Provider quota duration parsing.

use crate::KernelError;

/// Parse one or more quota duration segments and round their total up to seconds.
pub fn provider_quota_duration_seconds(text: &str) -> Result<Option<i64>, KernelError> {
    let mut bytes = text.trim().bytes().peekable();
    let mut number = String::new();
    let mut total = 0.0;
    let mut has_duration = false;
    while let Some(byte) = bytes.next() {
        if byte.is_ascii_digit() || byte == b'.' {
            number.push(char::from(byte));
            continue;
        }
        if byte.is_ascii_whitespace() {
            continue;
        }
        let Ok(amount) = number.parse::<f64>() else {
            return Ok(None);
        };
        total += match byte {
            b's' => amount,
            b'm' if bytes.next_if_eq(&b's').is_some() => amount / 1000.0,
            b'm' => amount * 60.0,
            b'h' => amount * 3600.0,
            b'd' => amount * 86400.0,
            _ => return Ok(None),
        };
        number.clear();
        has_duration = true;
    }
    if !number.is_empty() {
        let Ok(amount) = number.parse::<f64>() else {
            return Ok(None);
        };
        total += amount;
        has_duration = true;
    }
    Ok(has_duration.then(|| total.ceil() as i64))
}

#[cfg(test)]
#[path = "duration_tests.rs"]
mod tests;
