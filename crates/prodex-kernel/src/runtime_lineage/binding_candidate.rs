use super::COMPONENT_MAX_BYTES;
use crate::KernelError;

const BINDING_IDENTITY_MAX_BYTES: usize = 4_096;

/// Borrowed, secret-free provider identity fields used for hard-binding decisions.
///
/// `provider_id` uses `ProviderId`'s `repr(i64)` value. Credential, endpoint, and optional
/// profile identities are precomputed public identity digests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeLineageProviderBindingIdentity<'a> {
    /// Numeric `ProviderId` value.
    pub provider_id: i64,
    /// Rust-computed credential identity digest.
    pub credential_identity: &'a str,
    /// Rust-computed endpoint identity digest.
    pub endpoint_identity: &'a str,
    /// Optional Rust-computed profile identity digest.
    pub profile_identity: Option<&'a str>,
}

/// Inputs for local rewrite credential eligibility under a persisted hard binding.
#[derive(Clone, Copy, Debug)]
pub struct RuntimeLineageLocalRewriteCandidate<'a> {
    /// Expected local rewrite profile name.
    pub expected_profile: &'a str,
    /// Persisted binding profile name, or `None` when request has no binding.
    pub bound_profile: Option<&'a str>,
    /// Persisted secret-free provider identity, when present.
    pub bound_identity: Option<RuntimeLineageProviderBindingIdentity<'a>>,
    /// Candidate secret-free provider identity, when available.
    pub candidate_identity: Option<RuntimeLineageProviderBindingIdentity<'a>>,
}

/// Inputs for dispatch-time hard-binding validation.
#[derive(Clone, Copy, Debug)]
pub struct RuntimeLineageDispatchBindingCandidate<'a> {
    /// Selected provider's numeric `ProviderId` value.
    pub selected_provider_id: i64,
    /// Persisted secret-free provider identity, when present.
    pub bound_identity: Option<RuntimeLineageProviderBindingIdentity<'a>>,
    /// Selected identity, when dispatch has resolved it.
    pub selected_identity: Option<RuntimeLineageProviderBindingIdentity<'a>>,
}

/// Dispatch-time hard-binding outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeLineageDispatchBindingDecision {
    /// Binding permits the selected provider and identity.
    Allowed,
    /// Bound provider differs from the selected provider.
    ProviderUnavailable,
    /// Resolved provider identity differs from the bound identity.
    IdentityUnavailable,
}

fn valid_provider_id(provider_id: i64) -> bool {
    (0..=6).contains(&provider_id)
}

fn valid_identity_text(value: &str) -> bool {
    (1..=BINDING_IDENTITY_MAX_BYTES).contains(&value.len())
}

fn valid_binding_identity(identity: Option<RuntimeLineageProviderBindingIdentity<'_>>) -> bool {
    identity.is_none_or(|identity| {
        valid_provider_id(identity.provider_id)
            && valid_identity_text(identity.credential_identity)
            && valid_identity_text(identity.endpoint_identity)
            && identity.profile_identity.is_none_or(valid_identity_text)
    })
}

/// Decide whether a provider credential can serve a local rewrite request.
///
/// An unbound request accepts any available candidate. A bound request requires the expected
/// profile and every secret-free provider identity field to match exactly.
pub fn local_rewrite_candidate_allowed(
    input: RuntimeLineageLocalRewriteCandidate<'_>,
) -> Result<bool, KernelError> {
    if !valid_binding_identity(input.bound_identity)
        || !valid_binding_identity(input.candidate_identity)
    {
        return Err(KernelError::InvalidInput);
    }
    let Some(candidate) = input.candidate_identity else {
        return Ok(false);
    };
    let Some(bound_profile) = input.bound_profile else {
        return Ok(true);
    };

    Ok(
        (1..=COMPONENT_MAX_BYTES).contains(&input.expected_profile.len())
            && bound_profile == input.expected_profile
            && input.bound_identity == Some(candidate),
    )
}

/// Validate the selected provider and optional resolved identity against a hard binding.
///
/// When the binding has no identity, or dispatch has not resolved one yet, retain the legacy
/// provider-only validation behavior.
pub fn dispatch_binding_candidate_decision(
    input: RuntimeLineageDispatchBindingCandidate<'_>,
) -> Result<RuntimeLineageDispatchBindingDecision, KernelError> {
    use RuntimeLineageDispatchBindingDecision::{
        Allowed, IdentityUnavailable, ProviderUnavailable,
    };

    if !valid_provider_id(input.selected_provider_id)
        || !valid_binding_identity(input.bound_identity)
        || !valid_binding_identity(input.selected_identity)
    {
        return Err(KernelError::InvalidInput);
    }
    let Some(bound) = input.bound_identity else {
        return Ok(Allowed);
    };
    if bound.provider_id != input.selected_provider_id {
        return Ok(ProviderUnavailable);
    }
    Ok(
        if input
            .selected_identity
            .is_some_and(|selected| selected != bound)
        {
            IdentityUnavailable
        } else {
            Allowed
        },
    )
}

#[cfg(test)]
mod binding_candidate_tests {
    use super::*;

    fn identity<'a>(
        provider_id: i64,
        credential_identity: &'a str,
        endpoint_identity: &'a str,
        profile_identity: Option<&'a str>,
    ) -> RuntimeLineageProviderBindingIdentity<'a> {
        RuntimeLineageProviderBindingIdentity {
            provider_id,
            credential_identity,
            endpoint_identity,
            profile_identity,
        }
    }

    #[test]
    fn local_rewrite_candidate_requires_exact_profile_and_identity() {
        let bound = identity(
            1,
            "sha256:credential-a",
            "sha256:endpoint-a",
            Some("sha256:profile-a"),
        );
        let allowed = |bound_profile, bound_identity, candidate_identity| {
            local_rewrite_candidate_allowed(RuntimeLineageLocalRewriteCandidate {
                expected_profile: "local",
                bound_profile,
                bound_identity,
                candidate_identity,
            })
            .unwrap()
        };

        assert!(allowed(None, None, Some(bound)));
        assert!(!allowed(None, None, None));
        assert!(allowed(Some("local"), Some(bound), Some(bound)));
        assert!(!allowed(Some("other"), Some(bound), Some(bound)));
        assert!(!allowed(Some("local"), None, Some(bound)));
        assert!(!allowed(
            Some("local"),
            Some(bound),
            Some(identity(
                1,
                "sha256:credential-b",
                "sha256:endpoint-a",
                Some("sha256:profile-a"),
            )),
        ));
        assert!(!allowed(
            Some("local"),
            Some(bound),
            Some(identity(
                1,
                "sha256:credential-a",
                "sha256:endpoint-b",
                Some("sha256:profile-a"),
            )),
        ));
        assert!(!allowed(
            Some("local"),
            Some(bound),
            Some(identity(
                1,
                "sha256:credential-a",
                "sha256:endpoint-a",
                None,
            )),
        ));
        assert!(!allowed(
            Some("local"),
            Some(bound),
            Some(identity(
                2,
                "sha256:credential-a",
                "sha256:endpoint-a",
                Some("sha256:profile-a"),
            )),
        ));
    }

    #[test]
    fn dispatch_binding_preserves_provider_only_and_exact_identity_rules() {
        let bound = identity(
            1,
            "sha256:credential-a",
            "sha256:endpoint-a",
            Some("sha256:profile-a"),
        );
        let decision = |selected_provider_id, bound_identity, selected_identity| {
            dispatch_binding_candidate_decision(RuntimeLineageDispatchBindingCandidate {
                selected_provider_id,
                bound_identity,
                selected_identity,
            })
            .unwrap()
        };

        assert_eq!(
            decision(1, None, None),
            RuntimeLineageDispatchBindingDecision::Allowed
        );
        assert_eq!(
            decision(1, Some(bound), None),
            RuntimeLineageDispatchBindingDecision::Allowed
        );
        assert_eq!(
            decision(1, Some(bound), Some(bound)),
            RuntimeLineageDispatchBindingDecision::Allowed
        );
        assert_eq!(
            decision(2, Some(bound), None),
            RuntimeLineageDispatchBindingDecision::ProviderUnavailable
        );
        assert_eq!(
            decision(2, Some(bound), Some(bound)),
            RuntimeLineageDispatchBindingDecision::ProviderUnavailable
        );
        assert_eq!(
            decision(
                1,
                Some(bound),
                Some(identity(
                    1,
                    "sha256:credential-b",
                    "sha256:endpoint-a",
                    Some("sha256:profile-a"),
                )),
            ),
            RuntimeLineageDispatchBindingDecision::IdentityUnavailable
        );
    }

    #[test]
    fn unbound_dispatch_validates_provider_and_identity_byte_bounds() {
        let at_limit = "🦀".repeat(1_024);
        let oversized = format!("{at_limit}x");
        let decision = |selected_provider_id, selected_identity| {
            dispatch_binding_candidate_decision(RuntimeLineageDispatchBindingCandidate {
                selected_provider_id,
                bound_identity: None,
                selected_identity,
            })
        };

        assert_eq!(
            decision(6, Some(identity(6, &at_limit, "endpoint", None))),
            Ok(RuntimeLineageDispatchBindingDecision::Allowed)
        );
        assert_eq!(decision(7, None), Err(KernelError::InvalidInput));
        assert_eq!(
            decision(6, Some(identity(6, &oversized, "endpoint", None))),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            decision(6, Some(identity(6, "credential", "endpoint", Some("")))),
            Err(KernelError::InvalidInput)
        );
    }

    #[test]
    fn local_rewrite_bounds_matched_profile_names_in_bytes() {
        let at_limit = "🦀".repeat(256);
        let oversized = format!("{at_limit}x");
        let bound = identity(1, "credential", "endpoint", None);
        let allowed = |profile| {
            local_rewrite_candidate_allowed(RuntimeLineageLocalRewriteCandidate {
                expected_profile: profile,
                bound_profile: Some(profile),
                bound_identity: Some(bound),
                candidate_identity: Some(bound),
            })
        };

        assert_eq!(allowed(&at_limit), Ok(true));
        assert_eq!(allowed(&oversized), Ok(false));
    }
}
