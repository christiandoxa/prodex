//! Quotas-to-Codex header projection.

use crate::KernelError;

mod duration;
pub use duration::provider_quota_duration_seconds;

/// Classify a numeric reset as milliseconds, absolute seconds or relative seconds.
pub fn provider_quota_numeric_reset_epoch(number: i64, now: i64) -> Result<i64, KernelError> {
    Ok(if number > 10_000_000_000 {
        number / 1000
    } else if number > now.saturating_sub(60) {
        number
    } else {
        now.saturating_add(number.max(0))
    })
}

/// Add a nonnegative duration to the acquired wall clock.
pub fn provider_quota_duration_reset_epoch(seconds: i64, now: i64) -> Result<i64, KernelError> {
    if seconds < 0 {
        return Err(KernelError::InvalidInput);
    }
    Ok(now.saturating_add(seconds))
}

fn quota_mul_add(value: f64, multiplier: f64, addend: f64) -> f64 {
    // AArch64 release builds used fused operations at these rounding boundaries.
    if cfg!(target_arch = "aarch64") {
        value.mul_add(multiplier, addend)
    } else {
        value * multiplier + addend
    }
}

fn used_percent_text(amount: f64) -> String {
    if amount.is_nan() {
        return "NaN".to_owned();
    }
    let tenths = quota_mul_add(amount.clamp(0.0, 100.0), 10.0, 0.5) as u16;
    let (whole, fraction) = (tenths / 10, tenths % 10);
    if fraction == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{fraction}")
    }
}

/// Convert Gemini's remaining fraction to a clamped Codex used percentage.
pub fn provider_quota_gemini_used_percent(
    remaining_fraction: Option<f64>,
) -> Result<Option<String>, KernelError> {
    Ok(remaining_fraction
        .map(|remaining| used_percent_text(quota_mul_add(remaining, -100.0, 100.0))))
}

/// Convert finite OpenAI-compatible limit and remaining values to a Codex used percentage.
pub fn provider_quota_openai_used_percent(
    limit: Option<f64>,
    remaining: Option<f64>,
) -> Result<Option<String>, KernelError> {
    let Some((limit, remaining)) = limit
        .zip(remaining)
        .filter(|&(limit, remaining)| limit.is_finite() && remaining.is_finite() && limit > 0.0)
    else {
        return Ok(None);
    };
    Ok(Some(used_percent_text(
        (limit - remaining).max(0.0) / limit * 100.0,
    )))
}

/// Build a Codex quota ID using contextual lowercase and a collapsed ASCII separator.
pub fn provider_quota_limit_id(value: &str) -> Result<String, KernelError> {
    let lowered = value.trim().to_lowercase();
    let mut id = String::with_capacity(lowered.len());
    let mut dash_pending = false;
    for byte in lowered.bytes() {
        match byte {
            b'a'..=b'z' | b'0'..=b'9' => {
                if dash_pending {
                    id.push('-');
                }
                id.push(char::from(byte));
                dash_pending = false;
            }
            b'-' | b'_' => dash_pending = !id.is_empty(),
            _ => {}
        }
    }
    Ok(id)
}

fn clean_header(value: &str) -> String {
    value.trim().replace(['\r', '\n'], "")
}

/// Trim Unicode edge whitespace and remove all CR/LF from a header value.
pub fn provider_quota_clean_header(value: &str) -> Result<String, KernelError> {
    Ok(clean_header(value))
}

/// Use a nonblank model ID before falling back to the token type.
pub fn provider_quota_model_label(
    model_id: Option<&str>,
    token_type: Option<&str>,
) -> Result<Option<String>, KernelError> {
    let label = model_id
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(|label| label.strip_prefix("models/").unwrap_or(label))
        .or(token_type);
    Ok(label.map(clean_header).filter(|label| !label.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleaned_provider_headers_remove_crlf_and_unicode_edge_space() {
        for (text, expected) in [
            ("", ""),
            ("\r\n", ""),
            ("  hello  ", "hello"),
            ("\u{2003}東京\u{3000}", "東京"),
            ("first\r\nsecond", "firstsecond"),
            ("  first\r\n second  ", "first second"),
            ("  a\t b  ", "a\t b"),
            ("\u{200b}", "\u{200b}"),
            ("🌐\r\n東京", "🌐東京"),
        ] {
            assert_eq!(
                provider_quota_clean_header(text).unwrap(),
                expected,
                "{text:?}"
            );
        }
    }

    #[test]
    fn gemini_model_label_owns_source_precedence_prefix_and_unicode() {
        for (model, token, expected) in [
            (None, None, None),
            (None, Some(""), None),
            (Some(" "), Some("output"), Some("output")),
            (
                Some(" models/gemini-2.5-pro "),
                Some("irrelevant"),
                Some("gemini-2.5-pro"),
            ),
            (Some("models/"), Some("fallback"), None),
            (Some("models/🌐"), Some("ignored"), Some("🌐")),
            (
                Some("models\t/gemini"),
                Some("ignored"),
                Some("models\t/gemini"),
            ),
            (Some("\r\n\u{2003}models/東京\u{3000}"), None, Some("東京")),
            (None, Some("  input\r\n extra  "), Some("input extra")),
            (
                Some("MODELS/gemini"),
                Some("ignored"),
                Some("MODELS/gemini"),
            ),
        ] {
            assert_eq!(
                provider_quota_model_label(model, token).unwrap().as_deref(),
                expected,
                "{model:?}/{token:?}"
            );
        }
    }

    #[test]
    fn quota_reset_epoch_preserves_numeric_classification_and_saturation() {
        for (number, now, expected) in [
            (50, 1000, 1050),
            (940, 1000, 1940),
            (941, 1000, 941),
            (0, 1000, 1000),
            (-99, 1000, 1000),
            (10_000_000_000, 1000, 10_000_000_000),
            (10_000_000_001, 1000, 10_000_000),
            (i64::MAX, 1000, i64::MAX / 1000),
            (i64::MIN, i64::MIN, i64::MIN),
            (-1, i64::MIN, -1),
        ] {
            assert_eq!(
                provider_quota_numeric_reset_epoch(number, now).unwrap(),
                expected,
                "{number}/{now}"
            );
        }
        assert_eq!(
            provider_quota_duration_reset_epoch(-1, 100),
            Err(KernelError::InvalidInput)
        );
        for (duration, now, expected) in [
            (0, 100, 100),
            (12, 100, 112),
            (15, i64::MAX - 5, i64::MAX),
            (i64::MAX, 100, i64::MAX),
            (1, i64::MIN, i64::MIN + 1),
        ] {
            assert_eq!(
                provider_quota_duration_reset_epoch(duration, now).unwrap(),
                expected,
                "{duration}/{now}"
            );
        }
    }

    #[test]
    fn quota_limit_id_projects_ascii_and_collapses_separators() {
        for (input, expected) in [
            ("", ""),
            ("_---_", ""),
            (" Gemini_Responses  ", "gemini-responses"),
            ("GEMINI____TOKEN", "gemini-token"),
            ("A--b__c", "a-b-c"),
            ("a 🧭__b", "a-b"),
            ("  --a--b--  ", "a-b"),
            ("K-İ-ABC", "k-i-abc"),
            ("Σ", ""),
            ("-1-2--", "1-2"),
            ("aé_b", "a-b"),
            ("a\nb", "ab"),
        ] {
            assert_eq!(
                provider_quota_limit_id(input).unwrap(),
                expected,
                "{input:?}"
            );
        }
    }

    #[test]
    fn used_percent_preserves_provider_arithmetic_and_formatting() {
        let half_tenth = if cfg!(target_arch = "aarch64") {
            "0.2"
        } else {
            "0.3"
        };
        for (remaining, expected) in [
            (None, None),
            (Some(1.0), Some("0")),
            (Some(0.0), Some("100")),
            (Some(0.25), Some("75")),
            (Some(0.125), Some("87.5")),
            (Some(0.333), Some("66.7")),
            (Some(0.9975), Some(half_tenth)),
            (Some(1.1), Some("0")),
            (Some(-0.15), Some("100")),
            (Some(f64::NAN), Some("NaN")),
            (Some(f64::INFINITY), Some("0")),
            (Some(f64::NEG_INFINITY), Some("100")),
        ] {
            assert_eq!(
                provider_quota_gemini_used_percent(remaining)
                    .unwrap()
                    .as_deref(),
                expected,
                "remaining={remaining:?}"
            );
        }
        for (limit, remaining, expected) in [
            (None, Some(2.0), None),
            (Some(2.0), None, None),
            (Some(0.0), Some(0.0), None),
            (Some(-1.0), Some(0.0), None),
            (Some(100.0), Some(75.0), Some("25")),
            (Some(100.0), Some(0.0), Some("100")),
            (Some(100.0), Some(200.0), Some("0")),
            (Some(3.0), Some(1.0), Some("66.7")),
            (Some(1.0), Some(-10.0), Some("100")),
            (Some(f64::INFINITY), Some(1.0), None),
            (Some(f64::NAN), Some(1.0), None),
            (Some(1.0), Some(f64::NAN), None),
        ] {
            assert_eq!(
                provider_quota_openai_used_percent(limit, remaining)
                    .unwrap()
                    .as_deref(),
                expected,
                "{limit:?}/{remaining:?}"
            );
        }
    }
}
