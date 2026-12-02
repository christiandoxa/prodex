//! Local provider dispatch and upstream request shape policy.

use crate::KernelError;

const MAX_ATTEMPTS: usize = 256;
const MAX_BASE_PATH_BYTES: usize = 4_096;

#[repr(i64)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderDispatchKind {
    OpenAi = 0,
    Anthropic = 1,
    Copilot = 2,
    DeepSeek = 3,
    Gemini = 4,
    Kiro = 5,
}

#[repr(i64)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderUpstreamRouteKind {
    Responses = 0,
    Compact = 1,
    Standard = 3,
}

#[repr(i64)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderAuthShape {
    Preserve = 0,
    Bearer = 1,
    AnthropicBetaBearer = 2,
    XApiKey = 3,
    GoogleApiKey = 4,
}

pub fn provider_dispatch_plan(
    provider: i64,
    configured_provider: i64,
    endpoint: i64,
    _streaming: bool,
) -> Result<ProviderDispatchKind, KernelError> {
    if provider != configured_provider || !(0..=10).contains(&endpoint) {
        return Err(KernelError::InvalidInput);
    }
    use ProviderDispatchKind::*;
    match provider {
        0 => Ok(OpenAi),
        1 => Ok(Anthropic),
        2 => Ok(Copilot),
        3 => Ok(DeepSeek),
        4 => Ok(Gemini),
        5 => Ok(Kiro),
        _ => Err(KernelError::InvalidInput),
    }
}

pub fn provider_route_kind(endpoint: i64) -> Result<ProviderUpstreamRouteKind, KernelError> {
    use ProviderUpstreamRouteKind::*;
    match endpoint {
        0 | 2 => Ok(Responses),
        1 => Ok(Compact),
        3..=10 => Ok(Standard),
        _ => Err(KernelError::InvalidInput),
    }
}

pub fn standard_path_uses_chat(
    wire_format: i64,
    path_is_responses: bool,
) -> Result<bool, KernelError> {
    if !(0..=4).contains(&wire_format) {
        return Err(KernelError::InvalidInput);
    }
    Ok(wire_format == 1 && path_is_responses)
}

pub fn provider_auth_shape(
    provider: i64,
    credential_present: bool,
    native_messages: bool,
    openai_compatible: bool,
) -> Result<ProviderAuthShape, KernelError> {
    use ProviderAuthShape::*;
    Ok(match provider {
        0 if credential_present => Bearer,
        0 => Preserve,
        1 if credential_present => AnthropicBetaBearer,
        1 | 3 if native_messages => XApiKey,
        1..=3 => Bearer,
        4 if openai_compatible || credential_present => Bearer,
        4 => GoogleApiKey,
        _ => return Err(KernelError::InvalidInput),
    })
}

pub fn provider_attempt_index(
    candidate_count: usize,
    start: usize,
    offset: usize,
) -> Result<usize, KernelError> {
    if candidate_count > MAX_ATTEMPTS || start >= candidate_count || offset >= candidate_count {
        return Err(KernelError::InvalidInput);
    }
    Ok((start + offset) % candidate_count)
}

pub fn provider_attempt_label(
    candidate_count: usize,
    candidate_index: usize,
) -> Result<String, KernelError> {
    if candidate_count > MAX_ATTEMPTS || candidate_index >= candidate_count {
        return Err(KernelError::InvalidInput);
    }
    Ok(if candidate_count == 1 {
        "api-key".to_owned()
    } else {
        format!("api-key-{}", candidate_index + 1)
    })
}

pub fn provider_suffix_plan(mode: i64, value: &str) -> Result<i64, KernelError> {
    if value.len() > MAX_BASE_PATH_BYTES {
        return Err(KernelError::InvalidInput);
    }
    Ok(match mode {
        1 => i64::from(!value.ends_with("/openai")),
        0 if value.ends_with("/anthropic/v1") => 0,
        0 if value.ends_with("/anthropic") => 1,
        0 if value.ends_with("/v1") || value.ends_with("/beta") => 2,
        0 => 3,
        _ => return Err(KernelError::InvalidInput),
    })
}

pub fn self_test() -> bool {
    provider_dispatch_plan(0, 0, 0, false).is_ok_and(|value| value == ProviderDispatchKind::OpenAi)
        && provider_route_kind(1).is_ok_and(|value| value == ProviderUpstreamRouteKind::Compact)
        && standard_path_uses_chat(1, true).is_ok_and(|value| value)
        && provider_auth_shape(1, false, true, false)
            .is_ok_and(|value| value == ProviderAuthShape::XApiKey)
        && provider_attempt_index(3, 2, 1).is_ok_and(|value| value == 0)
        && provider_attempt_label(3, 1).is_ok_and(|value| value == "api-key-2")
        && provider_suffix_plan(0, "https://provider.example.com/v1").is_ok_and(|value| value == 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_and_route_covers_all_branches() {
        for provider in 0..=5 {
            assert_eq!(
                provider_dispatch_plan(provider, provider, 0, false).unwrap() as i64,
                provider
            );
            assert_eq!(
                provider_dispatch_plan(provider, (provider + 1) % 6, 0, false),
                Err(KernelError::InvalidInput)
            );
        }
        assert_eq!(
            provider_route_kind(0).unwrap(),
            ProviderUpstreamRouteKind::Responses
        );
        assert_eq!(
            provider_route_kind(1).unwrap(),
            ProviderUpstreamRouteKind::Compact
        );
        assert_eq!(
            provider_route_kind(2).unwrap(),
            ProviderUpstreamRouteKind::Responses
        );
        assert_eq!(
            provider_route_kind(10).unwrap(),
            ProviderUpstreamRouteKind::Standard
        );
        assert_eq!(provider_route_kind(11), Err(KernelError::InvalidInput));
    }

    #[test]
    fn auth_and_path_covers_precedence_boundaries() {
        assert_eq!(
            provider_auth_shape(0, false, false, false).unwrap(),
            ProviderAuthShape::Preserve
        );
        assert_eq!(
            provider_auth_shape(0, true, false, false).unwrap(),
            ProviderAuthShape::Bearer
        );
        assert_eq!(
            provider_auth_shape(1, false, true, false).unwrap(),
            ProviderAuthShape::XApiKey
        );
        assert_eq!(
            provider_auth_shape(1, true, true, false).unwrap(),
            ProviderAuthShape::AnthropicBetaBearer
        );
        assert_eq!(
            provider_auth_shape(3, false, true, false).unwrap(),
            ProviderAuthShape::XApiKey
        );
        assert_eq!(
            provider_auth_shape(4, false, false, false).unwrap(),
            ProviderAuthShape::GoogleApiKey
        );
        assert_eq!(
            provider_auth_shape(4, false, false, true).unwrap(),
            ProviderAuthShape::Bearer
        );
        assert_eq!(
            provider_auth_shape(5, false, false, false),
            Err(KernelError::InvalidInput)
        );
        assert!(standard_path_uses_chat(1, true).unwrap());
        assert!(!standard_path_uses_chat(1, false).unwrap());
        assert!(!standard_path_uses_chat(0, true).unwrap());
        assert_eq!(
            provider_suffix_plan(0, "https://provider.example.com/anthropic/v1").unwrap(),
            0
        );
        assert_eq!(
            provider_suffix_plan(0, "https://provider.example.com/anthropic").unwrap(),
            1
        );
        assert_eq!(
            provider_suffix_plan(0, "https://provider.example.com/beta").unwrap(),
            2
        );
        assert_eq!(
            provider_suffix_plan(0, "https://provider.example.com").unwrap(),
            3
        );
        assert_eq!(
            provider_suffix_plan(1, "https://provider.example.com/openai").unwrap(),
            0
        );
        assert_eq!(
            provider_suffix_plan(1, "https://provider.example.com/v1beta").unwrap(),
            1
        );
        assert_eq!(
            provider_suffix_plan(2, "https://provider.example.com"),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            provider_suffix_plan(0, &"x".repeat(4_097)),
            Err(KernelError::InvalidInput)
        );
    }

    #[test]
    fn attempt_plan_rejects_bad_inputs() {
        assert_eq!(provider_attempt_index(1, 0, 0).unwrap(), 0);
        assert_eq!(provider_attempt_index(3, 2, 1).unwrap(), 0);
        assert_eq!(provider_attempt_label(1, 0).unwrap(), "api-key");
        assert_eq!(provider_attempt_label(3, 2).unwrap(), "api-key-3");
        assert_eq!(
            provider_attempt_label(MAX_ATTEMPTS, MAX_ATTEMPTS - 1).unwrap(),
            "api-key-256"
        );
        assert_eq!(
            provider_attempt_index(MAX_ATTEMPTS + 1, 0, 0),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(provider_attempt_label(3, 3), Err(KernelError::InvalidInput));
    }
}
