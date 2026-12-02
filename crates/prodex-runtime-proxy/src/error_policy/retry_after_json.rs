use prodex_mojo_core::rich::{RUNTIME_RETRY_AFTER_TEXT_HEADER, runtime_retry_after_text_millis};
use serde_json::Value;
use std::{
    borrow::Cow,
    time::{Duration, SystemTime},
};

const MAX_DELAY: Duration = Duration::from_secs(300);

pub(super) fn retry_after(value: &Value, fallback: Option<Duration>) -> Option<Duration> {
    let now = SystemTime::now();
    let (primary, secondary) = match value.get("type").and_then(Value::as_str) {
        Some("response.failed") => (value.pointer("/response/error/headers"), None),
        Some("error") => (value.pointer("/error/headers"), value.get("headers")),
        _ => return fallback,
    };
    primary
        .and_then(|headers| retry_after_header(headers, now))
        .or_else(|| secondary.and_then(|headers| retry_after_header(headers, now)))
        .or(fallback)
}

fn retry_after_header(headers: &Value, now: SystemTime) -> Option<Duration> {
    // Match HeaderMap insertion order, including valid header values with invalid advice.
    let selected = headers
        .as_object()?
        .iter()
        .filter_map(|(name, value)| {
            if !name.eq_ignore_ascii_case("retry-after") {
                return None;
            }
            let value = match value {
                Value::String(value) => Cow::Borrowed(value.as_str()),
                Value::Number(value) => Cow::Owned(value.to_string()),
                Value::Bool(value) => Cow::Borrowed(if *value { "true" } else { "false" }),
                _ => return None,
            };
            value
                .bytes()
                .all(|byte| byte == b'\t' || byte >= 32 && byte != 127)
                .then_some(value)
        })
        .next_back()?;
    if !selected.is_ascii() {
        return None;
    }
    let text = selected.trim();
    if !text.is_empty() && text.bytes().all(|byte| byte == b'0') {
        return Some(Duration::ZERO);
    }
    runtime_retry_after_text_millis(RUNTIME_RETRY_AFTER_TEXT_HEADER, text)
        .ok()
        .flatten()
        .or_else(|| u64::try_from(decode_http_date_millis(text, now)).ok())
        .map(|millis| Duration::from_millis(millis).min(MAX_DELAY))
}

fn decode_http_date_millis(text: &str, now: SystemTime) -> i64 {
    httpdate::parse_http_date(text.trim())
        .ok()
        .map(|date| {
            // Round up so millisecond rounding cannot advance a deadline.
            let millis = date
                .duration_since(now)
                .unwrap_or_default()
                .as_nanos()
                .div_ceil(1_000_000);
            i64::try_from(millis).unwrap_or(i64::MAX)
        })
        .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_codec_rounds_up_without_restarting_or_advancing_the_deadline() {
        let deadline = std::time::UNIX_EPOCH + Duration::from_secs(100);
        let header = httpdate::fmt_http_date(deadline);
        // Sub-millisecond values representable on Windows' 100ns clock too.
        assert_eq!(
            decode_http_date_millis(&header, deadline - Duration::from_micros(1)),
            1
        );
        assert_eq!(
            decode_http_date_millis(&header, deadline - Duration::from_micros(999_999)),
            1000
        );
        assert_eq!(
            decode_http_date_millis(&header, deadline + Duration::from_secs(1)),
            0
        );
        assert_eq!(decode_http_date_millis("invalid", deadline), -1);
    }
}
