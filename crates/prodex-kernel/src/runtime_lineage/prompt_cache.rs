//! Prompt-cache keys and owner transitions; map access remains in the host.
use crate::KernelError;

#[derive(Clone, Copy, Debug)]
pub enum PromptCacheEvent {
    Remember,
    Hit(u64),
}

#[derive(Debug, PartialEq, Eq)]
pub enum PromptCacheKey<'a> {
    NoKey,
    NoCachedTokens,
    Value(&'a str),
}

#[derive(Clone, Copy, Debug)]
pub struct PromptCacheBindingFacts {
    pub same_owner: bool,
    pub bound_at: i64,
    pub cached_input_tokens: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptCacheOwnerUpdate {
    Inserted,
    Changed,
    Unchanged,
    Preserved,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PromptCacheUpdatePlan {
    pub owner: PromptCacheOwnerUpdate,
    pub bound_at: i64,
    pub cached_input_tokens: u64,
}

/// Normalizes a key after applying zero-token observation precedence.
pub fn prepare_prompt_cache_key(
    key: Option<&str>,
    event: PromptCacheEvent,
) -> Result<PromptCacheKey<'_>, KernelError> {
    if matches!(event, PromptCacheEvent::Hit(0)) {
        return Ok(PromptCacheKey::NoCachedTokens);
    }
    let key = key.unwrap_or_default().trim();
    Ok(if key.is_empty() {
        PromptCacheKey::NoKey
    } else {
        PromptCacheKey::Value(key)
    })
}

/// Plans an update from non-secret owner-equality, timestamp and token facts.
pub fn plan_prompt_cache_update(
    event: PromptCacheEvent,
    existing: Option<PromptCacheBindingFacts>,
    now: i64,
) -> Result<PromptCacheUpdatePlan, KernelError> {
    use PromptCacheOwnerUpdate::{Changed, Inserted, Preserved, Unchanged};

    let tokens = match event {
        PromptCacheEvent::Remember => 0,
        PromptCacheEvent::Hit(0) => return Err(KernelError::InvalidInput),
        PromptCacheEvent::Hit(tokens) => tokens,
    };
    let (owner, bound_at, cached_input_tokens) = match existing {
        None => (Inserted, now, tokens),
        Some(binding) if binding.same_owner => (
            Unchanged,
            binding.bound_at.max(now),
            binding.cached_input_tokens.max(tokens),
        ),
        // A recorded hit protects the owner from a remember or an equal or weaker hit.
        Some(binding)
            if binding.cached_input_tokens > 0 && tokens <= binding.cached_input_tokens =>
        {
            (
                Preserved,
                binding.bound_at.max(now),
                binding.cached_input_tokens,
            )
        }
        Some(_) => (Changed, now, tokens),
    };
    Ok(PromptCacheUpdatePlan {
        owner,
        bound_at,
        cached_input_tokens,
    })
}

#[cfg(test)]
#[path = "prompt_cache_tests.rs"]
mod tests;
