use crate::{MojoError, json::PROVIDER_ERROR_REJECTION_MAX_INPUT_BYTES};

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
enum ErrorClass {
    Auth = 0,
    Quota = 1,
    RateLimit = 2,
    Transient = 3,
    NotFound = 4,
    Other = 5,
}

fn classify(status: Option<u16>, code: Option<&str>, text: Option<&str>) -> (ErrorClass, u64) {
    if matches!(status, Some(401 | 403)) {
        return (ErrorClass::Auth, 0);
    }
    let code = code.unwrap_or_default().trim();
    let code_is = |alternatives: &[&str]| {
        alternatives
            .iter()
            .any(|value| code.eq_ignore_ascii_case(value))
    };
    let text_has = |value: &str| {
        text.is_some_and(|text| {
            text.as_bytes()
                .windows(value.len())
                .any(|window| window.eq_ignore_ascii_case(value.as_bytes()))
        })
    };
    if code_is(&["unauthenticated", "invalid_api_key", "authentication_error"]) {
        (ErrorClass::Auth, 0)
    } else if code_is(&[
        "insufficient_quota",
        "credit_balance_exhausted",
        "organization_spend_limit_exceeded",
        "project_spend_limit_exceeded",
        "quota_exhausted",
        "quota_exceeded",
        "resource_exhausted",
    ]) {
        (ErrorClass::Quota, 300_000)
    } else if code_is(&[
        "rate_limit_error",
        "rate_limit_exceeded",
        "rate_limit_exceeded_error",
        "slow_down",
    ]) {
        (ErrorClass::RateLimit, 60_000)
    } else if status == Some(404)
        || code_is(&["not_found_error", "model_not_supported"])
        || text_has("model is not supported")
    {
        (ErrorClass::NotFound, 0)
    } else if matches!(status, Some(500 | 502 | 503 | 504))
        || code_is(&["overloaded_error", "server_is_overloaded"])
        || text_has("overloaded")
    {
        (ErrorClass::Transient, 10_000)
    } else {
        (ErrorClass::Other, 0)
    }
}

/// Classifies one provider error and returns its class and cooldown.
pub fn provider_error_classify(
    status: Option<u16>,
    code: Option<&str>,
    text: Option<&str>,
) -> Result<(i64, u64), MojoError> {
    let (class, cooldown) = classify(status, code, text);
    Ok((class as i64, cooldown))
}

/// Classifies a bounded native SSE error event after acquisition of its JSON fields.
/// Nested error type takes precedence over nested error code and top-level code.
pub fn classify_native_event_error(
    event_type: Option<&str>,
    error_present: bool,
    error_type: Option<&str>,
    error_code: Option<&str>,
    top_code: Option<&str>,
) -> Result<Option<i64>, MojoError> {
    if [event_type, error_type, error_code, top_code]
        .into_iter()
        .flatten()
        .any(|field| field.len() > PROVIDER_ERROR_REJECTION_MAX_INPUT_BYTES)
    {
        return Err(MojoError::InvalidInput);
    }
    if !error_present && event_type != Some("error") {
        return Ok(None);
    }
    let code = error_type.or(error_code).or(top_code);
    let (class, _) = classify(None, code, None);
    Ok((class != ErrorClass::Other).then_some(class as i64))
}

#[cfg(test)]
mod tests {
    use super::{MojoError, PROVIDER_ERROR_REJECTION_MAX_INPUT_BYTES, classify_native_event_error};

    #[test]
    fn native_event_gate_and_code_precedence() {
        assert_eq!(
            classify_native_event_error(None, false, Some("rate_limit_exceeded"), None, None)
                .unwrap(),
            None
        );
        assert_eq!(
            classify_native_event_error(
                Some("error"),
                true,
                Some("rate_limit_exceeded"),
                Some("insufficient_quota"),
                Some("invalid_api_key")
            )
            .unwrap(),
            Some(2)
        );
        assert_eq!(
            classify_native_event_error(None, true, None, Some("insufficient_quota"), None)
                .unwrap(),
            Some(1)
        );
        assert_eq!(
            classify_native_event_error(None, true, None, None, None).unwrap(),
            None
        );
    }

    #[test]
    fn native_event_validates_all_fields_before_selecting_a_code() {
        let within_limit = "x".repeat(PROVIDER_ERROR_REJECTION_MAX_INPUT_BYTES);
        let over_limit = "x".repeat(PROVIDER_ERROR_REJECTION_MAX_INPUT_BYTES + 1);
        assert_eq!(
            classify_native_event_error(None, false, None, None, Some(&over_limit)),
            Err(MojoError::InvalidInput)
        );
        assert_eq!(
            classify_native_event_error(
                Some("error"),
                false,
                Some(""),
                Some("invalid_api_key"),
                Some(&within_limit)
            ),
            Ok(None)
        );
    }
}
