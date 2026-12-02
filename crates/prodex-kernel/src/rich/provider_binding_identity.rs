use crate::KernelError;

const MAX_CREDENTIAL_BYTES: usize = 4_096;
const MAX_PROFILE_BYTES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderBindingIdentityInputPlan {
    pub credential: String,
    pub endpoint: String,
    pub profile: Option<String>,
}

pub fn provider_binding_identity_inputs(
    credential: &str,
    endpoint: &str,
    profile: Option<&str>,
) -> Result<Option<ProviderBindingIdentityInputPlan>, KernelError> {
    let credential = credential.trim();
    let endpoint = endpoint.trim().trim_end_matches('/');
    let profile = profile.map(str::trim).filter(|value| !value.is_empty());

    if !valid_identity_text(credential, MAX_CREDENTIAL_BYTES)
        || !valid_identity_text(endpoint, usize::MAX)
        || profile.is_some_and(|value| !valid_identity_text(value, MAX_PROFILE_BYTES))
    {
        return Ok(None);
    }
    Ok(Some(ProviderBindingIdentityInputPlan {
        credential: credential.to_owned(),
        endpoint: endpoint.to_owned(),
        profile: profile.map(str::to_owned),
    }))
}

fn valid_identity_text(value: &str, max_bytes: usize) -> bool {
    !value.is_empty() && value.len() <= max_bytes && !value.chars().any(char::is_control)
}

pub fn provider_binding_identity_digest_is_public(value: &str) -> Result<bool, KernelError> {
    Ok(value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    }))
}

#[cfg(test)]
mod tests {
    use super::{provider_binding_identity_digest_is_public, provider_binding_identity_inputs};

    #[test]
    fn input_plan_trims_unicode_and_removes_endpoint_slashes() {
        let plan = provider_binding_identity_inputs(
            "\u{2003}credential-🦀\u{3000}",
            "https://example.com/v1///",
            Some("\u{2003}profile-雪\u{3000}"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(plan.credential, "credential-🦀");
        assert_eq!(plan.endpoint, "https://example.com/v1");
        assert_eq!(plan.profile.as_deref(), Some("profile-雪"));
    }

    #[test]
    fn input_plan_preserves_empty_profile_and_exact_byte_limits() {
        assert_eq!(
            provider_binding_identity_inputs(
                "credential",
                "https://example.com",
                Some(" \u{2003}")
            )
            .unwrap()
            .unwrap()
            .profile,
            None
        );
        assert!(
            provider_binding_identity_inputs(&"x".repeat(4_096), "https://example.com", None,)
                .unwrap()
                .is_some()
        );
        assert!(
            provider_binding_identity_inputs(&"x".repeat(4_097), "https://example.com", None,)
                .unwrap()
                .is_none()
        );
        assert!(
            provider_binding_identity_inputs(
                "credential",
                "https://example.com",
                Some(&"x".repeat(256)),
            )
            .unwrap()
            .is_some()
        );
        assert!(
            provider_binding_identity_inputs(
                "credential",
                "https://example.com",
                Some(&"x".repeat(257)),
            )
            .unwrap()
            .is_none()
        );
    }

    #[test]
    fn input_plan_rejects_controls_and_digest_validation_is_exact() {
        assert!(
            provider_binding_identity_inputs("credential\u{0000}", "https://example.com", None,)
                .unwrap()
                .is_none()
        );
        let valid = format!("sha256:{}", "a".repeat(64));
        assert!(provider_binding_identity_digest_is_public(&valid).unwrap());
        assert!(!provider_binding_identity_digest_is_public(&valid.to_uppercase()).unwrap());
        assert!(!provider_binding_identity_digest_is_public("sha256:abc").unwrap());
        assert!(
            !provider_binding_identity_digest_is_public(&format!("sha256:{}x", "a".repeat(64)))
                .unwrap()
        );
    }

    #[test]
    fn input_plan_matches_legacy_normalization_for_unicode_and_oversized_padding() {
        fn legacy(value: &str, maximum: usize) -> Option<String> {
            let trimmed = value.trim();
            (!trimmed.is_empty()
                && trimmed.len() <= maximum
                && trimmed.chars().all(|character| !character.is_control()))
            .then(|| trimmed.to_string())
        }

        let padded = format!(
            "{}credential{}",
            "\u{2003}".repeat(40_000),
            "\u{3000}".repeat(40_000)
        );
        for credential in [
            "",
            " \u{2003}",
            "\u{2003}credential-雪\u{3000}",
            "credential\u{0085}control",
            "credential\u{007f}control",
            &"x".repeat(4_096),
            &"x".repeat(4_097),
            padded.as_str(),
        ] {
            let expected_credential = legacy(credential, 4_096);
            let actual = provider_binding_identity_inputs(
                credential,
                "https://example.com/v1///",
                Some("\u{2003}profile-雪\u{3000}"),
            )
            .unwrap();
            assert_eq!(
                actual.as_ref().map(|plan| plan.credential.as_str()),
                expected_credential.as_deref(),
                "credential={credential:?}"
            );
            if let (Some(actual), Some(expected)) = (actual, expected_credential) {
                assert_eq!(actual.credential, expected);
                assert_eq!(actual.endpoint, "https://example.com/v1");
                assert_eq!(actual.profile.as_deref(), Some("profile-雪"));
            }
        }
    }
}
