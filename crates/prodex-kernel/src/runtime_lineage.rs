use crate::KernelError;

mod prompt_cache;
pub use prompt_cache::{
    PromptCacheBindingFacts, PromptCacheEvent, PromptCacheKey, PromptCacheOwnerUpdate,
    PromptCacheUpdatePlan, plan_prompt_cache_update, prepare_prompt_cache_key,
};

const COMPONENT_MAX_BYTES: usize = 1_024;
const KEY_MAX_BYTES: usize = 4_096;
const COMPACT_SESSION_PREFIX: &str = "__compact_session__:";
const COMPACT_TURN_PREFIX: &str = "__compact_turn_state__:";
const RESPONSE_TURN_PREFIX: &str = "__response_turn_state__:";
const INVALID_SUFFIX: &str = "__invalid__";

#[path = "runtime_lineage/binding_candidate.rs"]
mod binding_candidate;
pub use binding_candidate::{
    RuntimeLineageDispatchBindingCandidate, RuntimeLineageDispatchBindingDecision,
    RuntimeLineageLocalRewriteCandidate, RuntimeLineageProviderBindingIdentity,
    dispatch_binding_candidate_decision, local_rewrite_candidate_allowed,
};

/// Parsed response identity, binding profile, and modification timestamp.
#[derive(Debug, Clone, Copy)]
pub struct RuntimeLineageLatestBindingFact<'a> {
    pub response_id: Option<&'a str>,
    pub profile_name: &'a str,
    pub bound_at: i64,
}

/// Select the latest exact response/profile match, preferring the last candidate on ties.
pub fn runtime_lineage_latest_binding_index(
    candidates: &[RuntimeLineageLatestBindingFact<'_>],
    response_id: &str,
    profile_filter: Option<&str>,
) -> Result<Option<usize>, KernelError> {
    if candidates.len() > 65_536 {
        return Err(KernelError::InvalidInput);
    }
    Ok(candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| {
            candidate.response_id == Some(response_id)
                && profile_filter.is_none_or(|profile| candidate.profile_name == profile)
        })
        .max_by_key(|(_, candidate)| candidate.bound_at)
        .map(|(index, _)| index))
}

fn valid_lineage_text(value: &str, max_bytes: usize) -> bool {
    !value.is_empty() && value.len() <= max_bytes && !value.chars().any(char::is_control)
}

pub fn component_valid(value: &str) -> Result<bool, KernelError> {
    Ok(valid_lineage_text(value, COMPONENT_MAX_BYTES))
}

pub fn key_valid(value: &str) -> Result<bool, KernelError> {
    Ok(valid_lineage_text(value, KEY_MAX_BYTES))
}

pub fn is_response_turn_key(value: &str) -> Result<bool, KernelError> {
    Ok(value.starts_with(RESPONSE_TURN_PREFIX))
}

pub fn is_compact_session_key(value: &str) -> Result<bool, KernelError> {
    Ok(value.starts_with(COMPACT_SESSION_PREFIX))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeLineageIdentityFallback {
    Empty,
    Invalid,
}

/// Which validated binding identity source should own a continuation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeLineageBindingIdentitySource {
    None,
    Credential,
    Profile,
}

/// Select a credential identity first, falling back to a validated profile identity.
pub fn binding_identity_source(
    credential_present: bool,
    credential_valid: bool,
    profile_present: bool,
    profile_valid: bool,
) -> Result<RuntimeLineageBindingIdentitySource, KernelError> {
    if (credential_valid && !credential_present) || (profile_valid && !profile_present) {
        return Err(KernelError::InvalidInput);
    }
    Ok(if credential_valid {
        RuntimeLineageBindingIdentitySource::Credential
    } else if profile_valid {
        RuntimeLineageBindingIdentitySource::Profile
    } else {
        RuntimeLineageBindingIdentitySource::None
    })
}

pub fn identity_fallback_plan(
    response_id: Option<&str>,
    turn_state: Option<&str>,
    session_id: Option<&str>,
) -> Result<RuntimeLineageIdentityFallback, KernelError> {
    let has_identity = [response_id, turn_state, session_id]
        .into_iter()
        .flatten()
        .any(|value| !value.trim().is_empty());
    Ok(if has_identity {
        RuntimeLineageIdentityFallback::Invalid
    } else {
        RuntimeLineageIdentityFallback::Empty
    })
}

fn compact_key(prefix: &str, value: &str) -> String {
    let suffix = if valid_lineage_text(value, COMPONENT_MAX_BYTES) {
        value
    } else {
        INVALID_SUFFIX
    };
    format!("{prefix}{suffix}")
}

pub fn compact_session_key(value: &str) -> Result<String, KernelError> {
    Ok(compact_key(COMPACT_SESSION_PREFIX, value))
}

pub fn compact_turn_state_key(value: &str) -> Result<String, KernelError> {
    Ok(compact_key(COMPACT_TURN_PREFIX, value))
}

pub fn response_turn_state_key(response_id: &str, turn_state: &str) -> Result<String, KernelError> {
    if !valid_lineage_text(response_id, COMPONENT_MAX_BYTES)
        || !valid_lineage_text(turn_state, COMPONENT_MAX_BYTES)
    {
        return Ok(format!("{RESPONSE_TURN_PREFIX}{INVALID_SUFFIX}"));
    }
    Ok(format!(
        "{RESPONSE_TURN_PREFIX}{}:{response_id}:{turn_state}",
        response_id.len()
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeLineageCandidateKind {
    Owner,
    Unavailable,
    Conflict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeLineageIdentityAction {
    Keep,
    Set,
    Conflict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeLineageCandidatePlan {
    pub kind: RuntimeLineageCandidateKind,
    pub identity_action: RuntimeLineageIdentityAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeLineageResolutionKind {
    Unbound,
    Owned,
    Unavailable,
    Conflict,
}

pub fn candidate_plan(
    profile_valid: bool,
    conflict_sentinel: bool,
    profile_available: bool,
    binding_identity_present: bool,
    existing_identity_present: bool,
    binding_identity_matches: bool,
) -> Result<RuntimeLineageCandidatePlan, KernelError> {
    let identity_action = match (
        binding_identity_present,
        existing_identity_present,
        binding_identity_matches,
    ) {
        (true, false, _) => RuntimeLineageIdentityAction::Set,
        (true, true, false) => RuntimeLineageIdentityAction::Conflict,
        (false, _, _) | (true, true, true) => RuntimeLineageIdentityAction::Keep,
    };
    let kind = if !profile_valid
        || conflict_sentinel
        || identity_action == RuntimeLineageIdentityAction::Conflict
    {
        RuntimeLineageCandidateKind::Conflict
    } else if profile_available {
        RuntimeLineageCandidateKind::Owner
    } else {
        RuntimeLineageCandidateKind::Unavailable
    };
    Ok(RuntimeLineageCandidatePlan {
        kind,
        identity_action,
    })
}

pub fn resolution_plan(
    conflict: bool,
    owner_count: usize,
    unavailable_count: usize,
) -> Result<RuntimeLineageResolutionKind, KernelError> {
    let owners = i64::try_from(owner_count).map_err(|_| KernelError::InvalidInput)?;
    let unavailable = i64::try_from(unavailable_count).map_err(|_| KernelError::InvalidInput)?;
    Ok(match (conflict, owners, unavailable) {
        (false, 0, 0) => RuntimeLineageResolutionKind::Unbound,
        (false, 1, 0) => RuntimeLineageResolutionKind::Owned,
        (false, 0, 1) => RuntimeLineageResolutionKind::Unavailable,
        _ => RuntimeLineageResolutionKind::Conflict,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeLineageLookupAffinity {
    None,
    Bound,
    Fallback,
    Current,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeLineageOwnerKind {
    Unbound,
    Owned,
    Unavailable,
    Conflict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeLineageOwnerProfileAction {
    None,
    Owner,
    ConflictSentinel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeLineageOwnerLookupPlan {
    pub owner_kind: RuntimeLineageOwnerKind,
    pub profile_action: RuntimeLineageOwnerProfileAction,
}

pub fn lookup_affinity_plan(
    turn_state_present: bool,
    bound_present: bool,
    fallback_present: bool,
) -> Result<RuntimeLineageLookupAffinity, KernelError> {
    Ok(
        match (turn_state_present, bound_present, fallback_present) {
            (false, _, _) => RuntimeLineageLookupAffinity::None,
            (true, true, _) => RuntimeLineageLookupAffinity::Bound,
            (true, false, true) => RuntimeLineageLookupAffinity::Fallback,
            (true, false, false) => RuntimeLineageLookupAffinity::Current,
        },
    )
}

pub fn owner_lookup_plan(
    owner_kind: RuntimeLineageOwnerKind,
    expected_identity_present: bool,
    identity_matches: bool,
) -> Result<RuntimeLineageOwnerLookupPlan, KernelError> {
    let owner_kind = if owner_kind == RuntimeLineageOwnerKind::Owned
        && expected_identity_present
        && !identity_matches
    {
        RuntimeLineageOwnerKind::Unavailable
    } else {
        owner_kind
    };
    let profile_action = match owner_kind {
        RuntimeLineageOwnerKind::Unbound => RuntimeLineageOwnerProfileAction::None,
        RuntimeLineageOwnerKind::Owned => RuntimeLineageOwnerProfileAction::Owner,
        RuntimeLineageOwnerKind::Unavailable | RuntimeLineageOwnerKind::Conflict => {
            RuntimeLineageOwnerProfileAction::ConflictSentinel
        }
    };
    Ok(RuntimeLineageOwnerLookupPlan {
        owner_kind,
        profile_action,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RuntimeLineageReleasePlan {
    pub response: bool,
    pub turn_state: bool,
    pub session: bool,
    pub compact_session: bool,
}

pub fn release_plan(
    previous_response_present: bool,
    previous_response_matches: bool,
    turn_state_present: bool,
    turn_state_matches: bool,
    session_present: bool,
    session_matches: bool,
    compact_session_matches: bool,
) -> Result<RuntimeLineageReleasePlan, KernelError> {
    let release_session_affinity =
        session_present && !previous_response_present && !turn_state_present;
    Ok(RuntimeLineageReleasePlan {
        response: previous_response_present && previous_response_matches,
        turn_state: turn_state_present && turn_state_matches,
        session: release_session_affinity && session_matches,
        compact_session: release_session_affinity && compact_session_matches,
    })
}

pub fn dead_turn_state_release_plan(
    binding_matches: bool,
    surviving_lineage: bool,
) -> Result<bool, KernelError> {
    Ok(binding_matches && !surviving_lineage)
}

pub fn response_turn_state_parts(
    key: &str,
) -> Result<Option<(usize, usize, usize, usize)>, KernelError> {
    Ok(response_turn_state_offsets(key))
}

fn response_turn_state_offsets(key: &str) -> Option<(usize, usize, usize, usize)> {
    let payload = key.strip_prefix(RESPONSE_TURN_PREFIX)?;
    let separator = payload.bytes().position(|byte| !byte.is_ascii_digit())?;
    let value = payload[separator..].strip_prefix(':')?;
    let response_len = payload[..separator].parse::<usize>().ok()?;
    // The persisted length counts UTF-8 bytes. A colon can appear inside either component.
    let (response_id, turn_state) = value.split_at_checked(response_len)?;
    let turn_state = turn_state.strip_prefix(':')?;
    if !valid_lineage_text(response_id, COMPONENT_MAX_BYTES)
        || !valid_lineage_text(turn_state, COMPONENT_MAX_BYTES)
    {
        return None;
    }
    let response_start = key.len() - value.len();
    let response_end = response_start + response_len;
    Some((response_start, response_end, response_end + 1, key.len()))
}

#[cfg(test)]
#[path = "../tests/src/runtime_lineage/hard_binding_plan_tests.rs"]
mod hard_binding_plan_tests;

#[cfg(test)]
#[path = "../tests/src/runtime_lineage/release_plan_tests.rs"]
mod release_plan_tests;

mod session_epoch;
pub use session_epoch::{
    merge_session_release_epoch, session_binding_epoch, session_binding_survives_release,
};

pub use session_epoch::session_full_history_reset_allowed;

#[cfg(test)]
#[path = "../tests/src/runtime_lineage/latest_binding_tests.rs"]
mod latest_binding_tests;
