use crate::MojoError;

mod prompt_cache;
pub use prompt_cache::{
    PromptCacheBindingFacts, PromptCacheEvent, PromptCacheKey, PromptCacheOwnerUpdate,
    PromptCacheUpdatePlan, plan_prompt_cache_update, prepare_prompt_cache_key,
};

const ABI_VERSION: i64 = 1;
const COMPONENT_MAX_BYTES: usize = 1_024;
const KEY_MAX_BYTES: usize = 4_096;
const COMPACT_SESSION_PREFIX: &str = "__compact_session__:";
const COMPACT_TURN_PREFIX: &str = "__compact_turn_state__:";
const RESPONSE_TURN_PREFIX: &str = "__response_turn_state__:";
const INVALID_SUFFIX: &str = "__invalid__";

unsafe extern "C" {
    fn prodex_runtime_lineage_latest_turn_binding_v1(
        abi_version: i64,
        facts_address: u64,
        timestamps_address: u64,
        count: i64,
        response_address: u64,
        response_length: i64,
        profile_address: u64,
        profile_length: i64,
        profile_present: i64,
        result_address: u64,
    ) -> i64;
    fn prodex_runtime_lineage_identity_fallback_v1(
        abi_version: i64,
        response_address: u64,
        response_length: i64,
        turn_state_address: u64,
        turn_state_length: i64,
        session_address: u64,
        session_length: i64,
    ) -> i64;
    fn prodex_runtime_lineage_binding_identity_source_v1(
        abi_version: i64,
        credential_present: i64,
        credential_valid: i64,
        profile_present: i64,
        profile_valid: i64,
    ) -> i64;
    fn prodex_runtime_lineage_candidate_plan_v1(
        abi_version: i64,
        profile_valid: i64,
        conflict_sentinel: i64,
        profile_available: i64,
        binding_identity_present: i64,
        existing_identity_present: i64,
        binding_identity_matches: i64,
    ) -> i64;
    fn prodex_runtime_lineage_resolution_plan_v1(
        abi_version: i64,
        conflict: i64,
        owner_count: i64,
        unavailable_count: i64,
    ) -> i64;
    fn prodex_runtime_lineage_lookup_affinity_v1(
        abi_version: i64,
        turn_state_present: i64,
        bound_present: i64,
        fallback_present: i64,
    ) -> i64;
    fn prodex_runtime_lineage_owner_lookup_v1(
        abi_version: i64,
        owner_kind: i64,
        expected_identity_present: i64,
        identity_matches: i64,
    ) -> i64;
    fn prodex_runtime_lineage_release_plan_v1(
        abi_version: i64,
        previous_response_present: i64,
        previous_response_matches: i64,
        turn_state_present: i64,
        turn_state_matches: i64,
        session_present: i64,
        session_matches: i64,
        compact_session_matches: i64,
    ) -> i64;
    fn prodex_runtime_lineage_dead_turn_state_plan_v1(
        abi_version: i64,
        binding_matches: i64,
        surviving_lineage: i64,
    ) -> i64;
}

#[path = "runtime_lineage/binding_candidate.rs"]
mod binding_candidate;
pub use binding_candidate::{
    RuntimeLineageDispatchBindingCandidate, RuntimeLineageDispatchBindingDecision,
    RuntimeLineageLocalRewriteCandidate, RuntimeLineageProviderBindingIdentity,
    dispatch_binding_candidate_decision, local_rewrite_candidate_allowed,
};

/// Original parsed response identity, binding profile, and modification
/// timestamp. The Rust host only borrows compiled parser output; Mojo
/// chooses the latest matching candidate with later-input timestamp ties.
#[derive(Debug, Clone, Copy)]
pub struct RuntimeLineageLatestBindingFact<'a> {
    pub response_id: Option<&'a str>,
    pub profile_name: &'a str,
    pub bound_at: i64,
}

/// Select the original index of the latest qualifying turn-state binding.
/// The kernel handles exact response/profile filtering and signed time order.
pub fn runtime_lineage_latest_binding_index(
    candidates: &[RuntimeLineageLatestBindingFact<'_>],
    response_id: &str,
    profile_filter: Option<&str>,
) -> Result<Option<usize>, MojoError> {
    if candidates.len() > 65_536 {
        return Err(MojoError::InvalidInput);
    }
    let mut facts = Vec::<u64>::new();
    facts
        .try_reserve_exact(candidates.len().checked_mul(5).ok_or(MojoError::Capacity)?)
        .map_err(|_| MojoError::Capacity)?;
    let mut timestamps = Vec::<i64>::new();
    timestamps
        .try_reserve_exact(candidates.len())
        .map_err(|_| MojoError::Capacity)?;
    for candidate in candidates {
        let (address, length, present) = match candidate.response_id {
            Some(response) => (
                response.as_ptr() as usize as u64,
                u64::try_from(response.len()).map_err(|_| MojoError::InvalidInput)?,
                1_u64,
            ),
            None => (0_u64, 0_u64, 0_u64),
        };
        facts.extend([
            address,
            length,
            candidate.profile_name.as_ptr() as usize as u64,
            u64::try_from(candidate.profile_name.len()).map_err(|_| MojoError::InvalidInput)?,
            present,
        ]);
        timestamps.push(candidate.bound_at);
    }
    let (profile_address, profile_length, profile_present) = match profile_filter {
        Some(profile) => (
            profile.as_ptr() as usize as u64,
            i64::try_from(profile.len()).map_err(|_| MojoError::InvalidInput)?,
            1_i64,
        ),
        None => (0_u64, 0_i64, 0_i64),
    };
    let mut selected = -7_i64;
    match unsafe {
        prodex_runtime_lineage_latest_turn_binding_v1(
            ABI_VERSION,
            facts.as_ptr() as usize as u64,
            timestamps.as_ptr() as usize as u64,
            i64::try_from(candidates.len()).map_err(|_| MojoError::InvalidInput)?,
            response_id.as_ptr() as usize as u64,
            signed_len(response_id)?,
            profile_address,
            profile_length,
            profile_present,
            (&mut selected as *mut i64) as usize as u64,
        )
    } {
        0 => {}
        1 => return Err(MojoError::InvalidInput),
        4 => return Err(MojoError::AbiMismatch),
        _ => return Err(MojoError::InvalidOutput),
    }
    if selected == -1 {
        return Ok(None);
    }
    let index = usize::try_from(selected).map_err(|_| MojoError::InvalidOutput)?;
    if index >= candidates.len() {
        return Err(MojoError::InvalidOutput);
    }
    Ok(Some(index))
}

fn signed_len(value: &str) -> Result<i64, MojoError> {
    i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)
}

fn valid_lineage_text(value: &str, max_bytes: usize) -> bool {
    !value.is_empty() && value.len() <= max_bytes && !value.chars().any(char::is_control)
}

pub fn component_valid(value: &str) -> Result<bool, MojoError> {
    Ok(valid_lineage_text(value, COMPONENT_MAX_BYTES))
}

pub fn key_valid(value: &str) -> Result<bool, MojoError> {
    Ok(valid_lineage_text(value, KEY_MAX_BYTES))
}

pub fn is_response_turn_key(value: &str) -> Result<bool, MojoError> {
    Ok(value.starts_with(RESPONSE_TURN_PREFIX))
}

pub fn is_compact_session_key(value: &str) -> Result<bool, MojoError> {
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
) -> Result<RuntimeLineageBindingIdentitySource, MojoError> {
    match unsafe {
        prodex_runtime_lineage_binding_identity_source_v1(
            ABI_VERSION,
            i64::from(credential_present),
            i64::from(credential_valid),
            i64::from(profile_present),
            i64::from(profile_valid),
        )
    } {
        0 => Ok(RuntimeLineageBindingIdentitySource::None),
        1 => Ok(RuntimeLineageBindingIdentitySource::Credential),
        2 => Ok(RuntimeLineageBindingIdentitySource::Profile),
        -4 => Err(MojoError::AbiMismatch),
        -1 => Err(MojoError::InvalidInput),
        _ => Err(MojoError::InvalidOutput),
    }
}

fn optional_string_parts(value: Option<&str>) -> Result<(u64, i64), MojoError> {
    match value {
        Some(value) => Ok((value.as_ptr() as usize as u64, signed_len(value)?)),
        None => Ok((0, 0)),
    }
}

pub fn identity_fallback_plan(
    response_id: Option<&str>,
    turn_state: Option<&str>,
    session_id: Option<&str>,
) -> Result<RuntimeLineageIdentityFallback, MojoError> {
    let (response_address, response_length) = optional_string_parts(response_id)?;
    let (turn_state_address, turn_state_length) = optional_string_parts(turn_state)?;
    let (session_address, session_length) = optional_string_parts(session_id)?;
    match unsafe {
        prodex_runtime_lineage_identity_fallback_v1(
            ABI_VERSION,
            response_address,
            response_length,
            turn_state_address,
            turn_state_length,
            session_address,
            session_length,
        )
    } {
        0 => Ok(RuntimeLineageIdentityFallback::Empty),
        1 => Ok(RuntimeLineageIdentityFallback::Invalid),
        -4 => Err(MojoError::AbiMismatch),
        -1 => Err(MojoError::InvalidInput),
        _ => Err(MojoError::InvalidOutput),
    }
}

fn compact_key(prefix: &str, value: &str) -> String {
    let suffix = if valid_lineage_text(value, COMPONENT_MAX_BYTES) {
        value
    } else {
        INVALID_SUFFIX
    };
    format!("{prefix}{suffix}")
}

pub fn compact_session_key(value: &str) -> Result<String, MojoError> {
    Ok(compact_key(COMPACT_SESSION_PREFIX, value))
}

pub fn compact_turn_state_key(value: &str) -> Result<String, MojoError> {
    Ok(compact_key(COMPACT_TURN_PREFIX, value))
}

pub fn response_turn_state_key(response_id: &str, turn_state: &str) -> Result<String, MojoError> {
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
) -> Result<RuntimeLineageCandidatePlan, MojoError> {
    let result = unsafe {
        prodex_runtime_lineage_candidate_plan_v1(
            ABI_VERSION,
            i64::from(profile_valid),
            i64::from(conflict_sentinel),
            i64::from(profile_available),
            i64::from(binding_identity_present),
            i64::from(existing_identity_present),
            i64::from(binding_identity_matches),
        )
    };
    if result == -4 {
        return Err(MojoError::AbiMismatch);
    }
    if result < 0 {
        return Err(MojoError::InvalidInput);
    }
    let kind = match result & 0xff {
        1 => RuntimeLineageCandidateKind::Owner,
        2 => RuntimeLineageCandidateKind::Unavailable,
        3 => RuntimeLineageCandidateKind::Conflict,
        _ => return Err(MojoError::InvalidOutput),
    };
    let identity_action = match (result >> 8) & 0xff {
        0 => RuntimeLineageIdentityAction::Keep,
        1 => RuntimeLineageIdentityAction::Set,
        2 => RuntimeLineageIdentityAction::Conflict,
        _ => return Err(MojoError::InvalidOutput),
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
) -> Result<RuntimeLineageResolutionKind, MojoError> {
    let result = unsafe {
        prodex_runtime_lineage_resolution_plan_v1(
            ABI_VERSION,
            i64::from(conflict),
            i64::try_from(owner_count).map_err(|_| MojoError::InvalidInput)?,
            i64::try_from(unavailable_count).map_err(|_| MojoError::InvalidInput)?,
        )
    };
    match result {
        0 => Ok(RuntimeLineageResolutionKind::Unbound),
        1 => Ok(RuntimeLineageResolutionKind::Owned),
        2 => Ok(RuntimeLineageResolutionKind::Unavailable),
        3 => Ok(RuntimeLineageResolutionKind::Conflict),
        -1 => Err(MojoError::InvalidInput),
        _ => Err(MojoError::InvalidOutput),
    }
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
) -> Result<RuntimeLineageLookupAffinity, MojoError> {
    let result = unsafe {
        prodex_runtime_lineage_lookup_affinity_v1(
            ABI_VERSION,
            i64::from(turn_state_present),
            i64::from(bound_present),
            i64::from(fallback_present),
        )
    };
    match result {
        0 => Ok(RuntimeLineageLookupAffinity::None),
        1 => Ok(RuntimeLineageLookupAffinity::Bound),
        2 => Ok(RuntimeLineageLookupAffinity::Fallback),
        3 => Ok(RuntimeLineageLookupAffinity::Current),
        -1 => Err(MojoError::InvalidInput),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn owner_lookup_plan(
    owner_kind: RuntimeLineageOwnerKind,
    expected_identity_present: bool,
    identity_matches: bool,
) -> Result<RuntimeLineageOwnerLookupPlan, MojoError> {
    let owner_tag = match owner_kind {
        RuntimeLineageOwnerKind::Unbound => 0,
        RuntimeLineageOwnerKind::Owned => 1,
        RuntimeLineageOwnerKind::Unavailable => 2,
        RuntimeLineageOwnerKind::Conflict => 3,
    };
    let result = unsafe {
        prodex_runtime_lineage_owner_lookup_v1(
            ABI_VERSION,
            owner_tag,
            i64::from(expected_identity_present),
            i64::from(identity_matches),
        )
    };
    if result < 0 {
        return Err(MojoError::InvalidInput);
    }
    let owner_kind = match result & 0xff {
        0 => RuntimeLineageOwnerKind::Unbound,
        1 => RuntimeLineageOwnerKind::Owned,
        2 => RuntimeLineageOwnerKind::Unavailable,
        3 => RuntimeLineageOwnerKind::Conflict,
        _ => return Err(MojoError::InvalidOutput),
    };
    let profile_action = match (result >> 8) & 0xff {
        0 => RuntimeLineageOwnerProfileAction::None,
        1 => RuntimeLineageOwnerProfileAction::Owner,
        2 => RuntimeLineageOwnerProfileAction::ConflictSentinel,
        _ => return Err(MojoError::InvalidOutput),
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
) -> Result<RuntimeLineageReleasePlan, crate::MojoError> {
    let mask = unsafe {
        prodex_runtime_lineage_release_plan_v1(
            ABI_VERSION,
            i64::from(previous_response_present),
            i64::from(previous_response_matches),
            i64::from(turn_state_present),
            i64::from(turn_state_matches),
            i64::from(session_present),
            i64::from(session_matches),
            i64::from(compact_session_matches),
        )
    };
    if mask == -4 {
        return Err(crate::MojoError::AbiMismatch);
    }
    if !(0..=15).contains(&mask) {
        return Err(crate::MojoError::InvalidOutput);
    }
    Ok(RuntimeLineageReleasePlan {
        response: mask & 1 != 0,
        turn_state: mask & 2 != 0,
        session: mask & 4 != 0,
        compact_session: mask & 8 != 0,
    })
}

pub fn dead_turn_state_release_plan(
    binding_matches: bool,
    surviving_lineage: bool,
) -> Result<bool, crate::MojoError> {
    match unsafe {
        prodex_runtime_lineage_dead_turn_state_plan_v1(
            ABI_VERSION,
            i64::from(binding_matches),
            i64::from(surviving_lineage),
        )
    } {
        0 => Ok(false),
        1 => Ok(true),
        -4 => Err(crate::MojoError::AbiMismatch),
        -1 => Err(crate::MojoError::InvalidInput),
        _ => Err(crate::MojoError::InvalidOutput),
    }
}

pub fn response_turn_state_parts(
    key: &str,
) -> Result<Option<(usize, usize, usize, usize)>, MojoError> {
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
#[path = "../tests/src/runtime_lineage/compiled_lineage_latest_binding_tests.rs"]
mod compiled_lineage_latest_binding_tests;
