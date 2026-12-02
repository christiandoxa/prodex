use super::*;

#[test]
fn prompt_cache_keys_preserve_unicode_nul_and_zero_hit_precedence() {
    for key in [None, Some(""), Some(" \u{2003}\u{3000}\n")] {
        assert_eq!(
            prepare_prompt_cache_key(key, PromptCacheEvent::Remember),
            Ok(PromptCacheKey::NoKey)
        );
        assert_eq!(
            prepare_prompt_cache_key(key, PromptCacheEvent::Hit(0)),
            Ok(PromptCacheKey::NoCachedTokens)
        );
    }
    let key = "\u{2003}cache\0東京\u{3000}";
    assert_eq!(
        prepare_prompt_cache_key(Some(key), PromptCacheEvent::Hit(u64::MAX)),
        Ok(PromptCacheKey::Value("cache\0東京"))
    );
    assert_eq!(
        prepare_prompt_cache_key(Some(key), PromptCacheEvent::Hit(0)),
        Ok(PromptCacheKey::NoCachedTokens)
    );
    let large = "x".repeat(65_537);
    assert_eq!(
        prepare_prompt_cache_key(Some(&large), PromptCacheEvent::Remember),
        Ok(PromptCacheKey::Value(&large))
    );
}

#[test]
fn prompt_cache_updates_preserve_owner_timestamp_and_unsigned_token_rules() {
    let existing = |same_owner, bound_at, cached_input_tokens| {
        Some(PromptCacheBindingFacts {
            same_owner,
            bound_at,
            cached_input_tokens,
        })
    };
    for (event, facts, now, owner, bound_at, cached_input_tokens) in [
        (
            PromptCacheEvent::Remember,
            None,
            -1,
            PromptCacheOwnerUpdate::Inserted,
            -1,
            0,
        ),
        (
            PromptCacheEvent::Hit(u64::MAX),
            None,
            i64::MIN,
            PromptCacheOwnerUpdate::Inserted,
            i64::MIN,
            u64::MAX,
        ),
        (
            PromptCacheEvent::Remember,
            existing(false, 10, 0),
            -1,
            PromptCacheOwnerUpdate::Changed,
            -1,
            0,
        ),
        (
            PromptCacheEvent::Remember,
            existing(false, 10, 1),
            -1,
            PromptCacheOwnerUpdate::Preserved,
            10,
            1,
        ),
        (
            PromptCacheEvent::Hit(1),
            existing(true, i64::MAX, u64::MAX),
            -1,
            PromptCacheOwnerUpdate::Unchanged,
            i64::MAX,
            u64::MAX,
        ),
        (
            PromptCacheEvent::Hit(u64::MAX),
            existing(false, 10, u64::MAX - 1),
            -1,
            PromptCacheOwnerUpdate::Changed,
            -1,
            u64::MAX,
        ),
        (
            PromptCacheEvent::Hit(u64::MAX),
            existing(false, 10, u64::MAX),
            20,
            PromptCacheOwnerUpdate::Preserved,
            20,
            u64::MAX,
        ),
        (
            PromptCacheEvent::Hit(1),
            existing(true, i64::MIN, 0),
            i64::MIN,
            PromptCacheOwnerUpdate::Unchanged,
            i64::MIN,
            1,
        ),
    ] {
        assert_eq!(
            plan_prompt_cache_update(event, facts, now),
            Ok(PromptCacheUpdatePlan {
                owner,
                bound_at,
                cached_input_tokens
            })
        );
    }
    for facts in [None, existing(false, 10, 1), existing(true, 10, 1)] {
        assert_eq!(
            plan_prompt_cache_update(PromptCacheEvent::Hit(0), facts, 0),
            Err(KernelError::InvalidInput)
        );
    }
}
