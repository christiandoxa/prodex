pub(crate) struct PromptCacheAffinity<'a> {
    key_seed: Option<u64>,
    owner: Option<&'a str>,
}

impl<'a> PromptCacheAffinity<'a> {
    pub(crate) fn new(key: Option<&str>, owner: Option<&'a str>) -> Self {
        let key_seed = key.map(str::trim).filter(|key| !key.is_empty()).map(|key| {
            let hash = extend_fnv1a64(FNV1A64_OFFSET_BASIS, b"prodex-prompt-cache-affinity-v1\0");
            extend_fnv1a64(extend_fnv1a64(hash, key.as_bytes()), b"\0")
        });
        Self {
            key_seed,
            owner: owner.map(str::trim).filter(|owner| !owner.is_empty()),
        }
    }

    pub(crate) fn key(&self, profile: &str) -> (u8, u64) {
        match self.key_seed {
            Some(seed) if self.owner != Some(profile) => (
                u8::from(self.owner.is_some()),
                u64::MAX - extend_fnv1a64(seed, profile.as_bytes()),
            ),
            _ => (0, 0),
        }
    }
}

pub fn runtime_prompt_cache_affinity_batch(
    prompt_cache_key: Option<&str>,
    prompt_cache_owner_profile: Option<&str>,
    profiles: &[&str],
) -> Vec<(u8, u64)> {
    let affinity = PromptCacheAffinity::new(prompt_cache_key, prompt_cache_owner_profile);
    profiles
        .iter()
        .map(|profile| affinity.key(profile))
        .collect()
}

pub fn runtime_prompt_cache_affinity_sort_key(
    prompt_cache_key: Option<&str>,
    profile_name: &str,
) -> u64 {
    PromptCacheAffinity::new(prompt_cache_key, None)
        .key(profile_name)
        .1
}
use crate::{FNV1A64_OFFSET_BASIS, extend_fnv1a64};
