//! Interpret Gemini's explicit duration, message markers, and integer retry headers.

use crate::KernelError;

#[repr(i64)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeminiRetryTextKind {
    Duration,
    Message,
    HeaderSeconds,
}

fn positive_milliseconds(number: &str, multiplier: f64) -> Option<u64> {
    let number = number.parse::<f64>().ok()?;
    (number.is_finite() && number > 0.0).then(|| (number * multiplier).ceil() as u64)
}

fn message_delay(message: &str) -> Option<u64> {
    ["please retry in ", "suggested retry after "]
        .into_iter()
        .find_map(|marker| {
            let offset = message
                .as_bytes()
                .windows(marker.len())
                .position(|window| window.eq_ignore_ascii_case(marker.as_bytes()))?;
            let tail = message[offset + marker.len()..].trim_start();
            let numeric_end = tail
                .bytes()
                .take_while(|byte| byte.is_ascii_digit() || *byte == b'.')
                .count();
            let (number, suffix) = tail.split_at(numeric_end);
            let multiplier = match suffix.as_bytes() {
                [b'm' | b'M', b's' | b'S', ..] => 1.0,
                [b's' | b'S', ..] => 1000.0,
                _ => return None,
            };
            positive_milliseconds(number, multiplier)
        })
}

pub fn gemini_retry_text_delay_ms(
    kind: GeminiRetryTextKind,
    text: &str,
) -> Result<Option<u64>, KernelError> {
    Ok(match kind {
        GeminiRetryTextKind::Duration => {
            let text = text.trim();
            text.strip_suffix("ms")
                .map(|number| (number, 1.0))
                .or_else(|| text.strip_suffix('s').map(|number| (number, 1000.0)))
                .and_then(|(number, multiplier)| positive_milliseconds(number.trim(), multiplier))
        }
        GeminiRetryTextKind::Message => message_delay(text),
        GeminiRetryTextKind::HeaderSeconds => text
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|&seconds| seconds > 0)
            .map(|seconds| seconds.saturating_mul(1000)),
    })
}

#[cfg(test)]
#[path = "retry_duration_tests.rs"]
mod tests;
