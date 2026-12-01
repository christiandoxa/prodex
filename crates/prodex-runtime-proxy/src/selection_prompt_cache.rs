pub(crate) struct PromptCacheAffinity<'a> {
    key_seed: Option<u64>,
    owner: Option<&'a str>,
}

impl<'a> PromptCacheAffinity<'a> {
    pub(crate) fn new(key: Option<&str>, owner: Option<&'a str>) -> Self {
        let key_seed = key.map(str::trim).filter(|key| !key.is_empty()).map(|key| {
            let hash = hash_bytes(
                14_695_981_039_346_656_037,
                b"prodex-prompt-cache-affinity-v1\0",
            );
            hash_bytes(hash_bytes(hash, key.as_bytes()), b"\0")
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
                u64::MAX - hash_bytes(seed, profile.as_bytes()),
            ),
            _ => (0, 0),
        }
    }
}

fn hash_bytes(seed: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(seed, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(1_099_511_628_211)
    })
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
