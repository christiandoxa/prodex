use crate::KernelError;

mod binding_prune;
pub use binding_prune::binding_prune_indices;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProviderCapabilitiesPlan {
    pub route_policy: i64,
    pub quota_shape: i64,
    pub uses_openai_client_format: bool,
    pub supports_runtime_rotation: bool,
    pub provider_priority: usize,
    pub supports_remote_compact_affinity: bool,
    pub supports_websocket_reuse: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingMergeChoice {
    Conflict,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BindingMergePlan {
    pub choice: BindingMergeChoice,
    pub bound_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveProfileChoice {
    None,
    Existing,
    Incoming,
}

pub fn provider_capabilities(provider_kind: u8) -> Result<ProviderCapabilitiesPlan, KernelError> {
    // Route: native Codex = 0, Responses adapter = 1, external CLI = 2.
    // Quota: OpenAI = 0, Gemini = 1, Copilot = 2, external = 3.
    let (route_policy, quota_shape) = match provider_kind {
        0 => (0, 0),
        1 => (1, 1),
        2 | 4 => (1, 3),
        3 => (1, 2),
        5 => (2, 3),
        _ => return Err(KernelError::InvalidInput),
    };
    let native = route_policy == 0;
    Ok(ProviderCapabilitiesPlan {
        route_policy,
        quota_shape,
        uses_openai_client_format: route_policy != 2,
        supports_runtime_rotation: native,
        provider_priority: usize::from(!native),
        supports_remote_compact_affinity: native,
        supports_websocket_reuse: native,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn binding_merge_plan(
    left_conflict: bool,
    right_conflict: bool,
    profile_names_equal: bool,
    left_identity_present: bool,
    right_identity_present: bool,
    identities_conflict: bool,
    left_bound_at: i64,
    right_bound_at: i64,
) -> Result<BindingMergePlan, KernelError> {
    let choice = if left_conflict || right_conflict || !profile_names_equal || identities_conflict {
        BindingMergeChoice::Conflict
    } else if (right_identity_present, right_bound_at) > (left_identity_present, left_bound_at) {
        // Keep a known identity even when the other binding is newer.
        BindingMergeChoice::Right
    } else {
        BindingMergeChoice::Left
    };
    Ok(BindingMergePlan {
        choice,
        bound_at: left_bound_at.max(right_bound_at),
    })
}

pub fn active_profile_choice(
    existing_present: bool,
    incoming_present: bool,
    names_equal: bool,
    existing_selected_at: Option<i64>,
    incoming_selected_at: Option<i64>,
) -> Result<ActiveProfileChoice, KernelError> {
    Ok(match (existing_present, incoming_present) {
        (false, false) => ActiveProfileChoice::None,
        (true, false) => ActiveProfileChoice::Existing,
        (true, true) if !names_equal && existing_selected_at > incoming_selected_at => {
            ActiveProfileChoice::Existing
        }
        (_, true) => ActiveProfileChoice::Incoming,
    })
}

pub fn last_run_selection_keep(
    profile_exists: bool,
    timestamp: i64,
    now: i64,
    retention_seconds: i64,
) -> Result<bool, KernelError> {
    Ok(profile_exists && timestamp >= now.saturating_sub(retention_seconds))
}

pub fn binding_keep(
    conflict: bool,
    identity_present: bool,
    profile_exists: bool,
    bound_at: i64,
    now: i64,
    retention_seconds: i64,
    apply_retention: bool,
) -> Result<bool, KernelError> {
    if conflict {
        return Ok(true);
    }
    let recognized = identity_present || profile_exists;
    if apply_retention {
        last_run_selection_keep(recognized, bound_at, now, retention_seconds)
    } else {
        Ok(recognized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_policy_preserves_provider_capabilities_and_retention() {
        let openai = provider_capabilities(0).unwrap();
        assert_eq!(openai.route_policy, 0);
        assert_eq!(openai.quota_shape, 0);
        assert!(openai.supports_runtime_rotation);
        assert_eq!(openai.provider_priority, 0);

        let gemini = provider_capabilities(1).unwrap();
        assert_eq!(gemini.route_policy, 1);
        assert_eq!(gemini.quota_shape, 1);
        assert!(!gemini.supports_runtime_rotation);
        assert_eq!(provider_capabilities(6), Err(KernelError::InvalidInput));

        assert_eq!(
            binding_merge_plan(false, false, true, false, true, false, 10, 20).unwrap(),
            BindingMergePlan {
                choice: BindingMergeChoice::Right,
                bound_at: 20,
            }
        );
        assert_eq!(
            active_profile_choice(true, true, false, Some(20), Some(10)).unwrap(),
            ActiveProfileChoice::Existing
        );
        assert_eq!(
            active_profile_choice(true, true, false, Some(i64::MIN), None),
            Ok(ActiveProfileChoice::Existing)
        );
        assert!(last_run_selection_keep(true, 10, 20, 10).unwrap());
        assert!(!last_run_selection_keep(true, 9, 20, 10).unwrap());
        assert!(binding_keep(true, false, false, i64::MIN, i64::MAX, 0, true).unwrap());
    }
}
