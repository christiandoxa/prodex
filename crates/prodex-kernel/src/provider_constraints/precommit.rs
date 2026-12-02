use crate::KernelError;

const QUOTA: i64 = 1;
const RATE_LIMIT: i64 = 2;
const TRANSIENT: i64 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderPrecommitLiveProgress {
    QuotaBlocked,
    RateLimited,
    Overloaded,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderPrecommitSseAction {
    None,
    QuotaBlocked,
    RateLimited,
    Overloaded,
    PreviousResponseNotFound,
    Commit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderPrecommitHealthAction {
    None,
    TransportFailure,
    Overload,
    Commit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderPrecommitMetricClass {
    Success,
    ProviderError,
    RateLimited,
    Overloaded,
    TransportError,
}

pub fn provider_precommit_buffered_fallback_class(
    status: u16,
    error_class: i64,
    explicit_rate_limit_marker: bool,
) -> Result<Option<i64>, KernelError> {
    if !(0..=5).contains(&error_class) {
        return Err(KernelError::InvalidInput);
    }
    let eligible = matches!(error_class, QUOTA | TRANSIENT)
        || error_class == RATE_LIMIT && explicit_rate_limit_marker;
    Ok((status >= 400 && eligible).then_some(error_class))
}

pub fn provider_precommit_live_fallback_class(
    progress: ProviderPrecommitLiveProgress,
    error_class: i64,
) -> Result<Option<i64>, KernelError> {
    if !(0..=5).contains(&error_class) {
        return Err(KernelError::InvalidInput);
    }
    let retry_class = matches!(error_class, QUOTA | RATE_LIMIT | TRANSIENT).then_some(error_class);
    Ok(match progress {
        ProviderPrecommitLiveProgress::QuotaBlocked => Some(retry_class.unwrap_or(QUOTA)),
        ProviderPrecommitLiveProgress::RateLimited => Some(RATE_LIMIT),
        ProviderPrecommitLiveProgress::Overloaded => Some(retry_class.unwrap_or(TRANSIENT)),
        ProviderPrecommitLiveProgress::Other => None,
    })
}

fn eligible_event_stream(status: u16, content_type_event_stream: bool, prefix_empty: bool) -> bool {
    (200..300).contains(&status) && content_type_event_stream && prefix_empty
}

pub fn provider_precommit_should_prefetch(
    provider: i64,
    native_anthropic_messages: bool,
    responses_route: bool,
    status: u16,
    content_type_event_stream: bool,
    prefix_empty: bool,
) -> Result<bool, KernelError> {
    if !(0..=5).contains(&provider) {
        return Err(KernelError::InvalidInput);
    }
    Ok(!native_anthropic_messages
        && matches!(provider, 0 | 3 | 4)
        && responses_route
        && eligible_event_stream(status, content_type_event_stream, prefix_empty))
}

pub fn provider_precommit_native_first_should_prefetch(
    native_anthropic_messages: bool,
    status: u16,
    content_type_event_stream: bool,
    prefix_empty: bool,
) -> Result<bool, KernelError> {
    Ok(native_anthropic_messages
        && eligible_event_stream(status, content_type_event_stream, prefix_empty))
}

/// Combines the OpenAI credential retry gates after response body classification.
pub fn provider_precommit_openai_credential_retry(
    status: u16,
    retryable_429: bool,
    hard_binding: bool,
    provider_retry_allowed: bool,
) -> Result<bool, KernelError> {
    Ok(!hard_binding && provider_retry_allowed && (status != 429 || retryable_429))
}

pub fn provider_precommit_sse_action(
    quota_blocked: bool,
    rate_limited: bool,
    overloaded: bool,
    previous_response_not_found: bool,
    hold_event: bool,
) -> Result<ProviderPrecommitSseAction, KernelError> {
    use ProviderPrecommitSseAction as Action;
    Ok(if quota_blocked {
        Action::QuotaBlocked
    } else if rate_limited {
        Action::RateLimited
    } else if overloaded {
        Action::Overloaded
    } else if previous_response_not_found {
        Action::PreviousResponseNotFound
    } else if hold_event {
        Action::None
    } else {
        Action::Commit
    })
}

fn checked_fallback_class(fallback_class: Option<i64>) -> Result<Option<i64>, KernelError> {
    match fallback_class {
        None | Some(-1) => Ok(None),
        Some(0..=5) => Ok(fallback_class),
        Some(_) => Err(KernelError::InvalidInput),
    }
}

pub fn provider_precommit_health_action(
    result_ok: bool,
    status: u16,
    fallback_class: Option<i64>,
) -> Result<ProviderPrecommitHealthAction, KernelError> {
    use ProviderPrecommitHealthAction as Action;
    let class = checked_fallback_class(fallback_class)?;
    Ok(match (result_ok, status, class) {
        (false, _, _) => Action::TransportFailure,
        (true, 503, _) | (true, _, Some(TRANSIENT)) => Action::Overload,
        (true, 200..=399, None) => Action::Commit,
        (true, _, _) => Action::None,
    })
}

pub fn provider_precommit_metric_class(
    result_ok: bool,
    status: u16,
    fallback_class: Option<i64>,
) -> Result<ProviderPrecommitMetricClass, KernelError> {
    use ProviderPrecommitMetricClass as Class;
    let class = checked_fallback_class(fallback_class)?;
    Ok(match (result_ok, status, class) {
        (false, _, _) => Class::TransportError,
        (true, _, Some(QUOTA | RATE_LIMIT)) => Class::RateLimited,
        (true, 503, _) | (true, _, Some(TRANSIENT)) => Class::Overloaded,
        (true, 200..=399, _) => Class::Success,
        (true, _, _) => Class::ProviderError,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_and_metrics_handle_fallback_class_before_response_status() {
        assert_eq!(
            provider_precommit_health_action(true, 299, Some(-1)),
            Ok(ProviderPrecommitHealthAction::Commit)
        );
        assert_eq!(
            provider_precommit_health_action(false, 503, Some(6)),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            provider_precommit_health_action(true, 200, Some(TRANSIENT)),
            Ok(ProviderPrecommitHealthAction::Overload)
        );
        assert_eq!(
            provider_precommit_metric_class(true, 503, Some(QUOTA)),
            Ok(ProviderPrecommitMetricClass::RateLimited)
        );
        assert_eq!(
            provider_precommit_metric_class(true, 503, Some(-1)),
            Ok(ProviderPrecommitMetricClass::Overloaded)
        );
    }
}
