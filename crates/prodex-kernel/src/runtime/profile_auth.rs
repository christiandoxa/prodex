//! Runtime usage-auth cache revalidation and HTTP failure scoring.
use crate::KernelError;

/// Choose whether cached usage auth needs a new background inspection.
/// The host still gets quota-auth proactive-refresh advice separately.
pub fn profile_usage_auth_revalidation_due(
    now: i64,
    checked_at: i64,
    fresh_seconds: i64,
    proactive_refresh: bool,
) -> Result<bool, KernelError> {
    Ok(now < checked_at || now.saturating_sub(checked_at) >= fresh_seconds || proactive_refresh)
}

/// Compute the score to persist following an HTTP auth failure.
/// A 401 receives the supplied unauthorized score; all other codes receive
/// the historical alternate score.
pub fn profile_auth_failure_next_score(
    status: u16,
    existing_score: u32,
    unauthorized_score: u32,
    alternate_score: u32,
) -> Result<u32, KernelError> {
    let failure_score = if status == 401 {
        unauthorized_score
    } else {
        alternate_score
    };
    Ok(existing_score.max(failure_score))
}

/// Authentication evidence available to a runtime profile summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileCachedAuthSource {
    None,
    UsageAuth,
    Probe,
}

pub fn profile_cached_auth_source(
    usage_auth_present: bool,
    probe_present: bool,
) -> Result<ProfileCachedAuthSource, KernelError> {
    Ok(match (usage_auth_present, probe_present) {
        (true, _) => ProfileCachedAuthSource::UsageAuth,
        (false, true) => ProfileCachedAuthSource::Probe,
        (false, false) => ProfileCachedAuthSource::None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_cache_refresh_respects_clock_jump_ttl_and_proactive_flag() {
        for (now, checked_at, ttl, proactive, due) in [
            (100, 100, 30, false, false),
            (129, 100, 30, false, false),
            (130, 100, 30, false, true),
            (80, 100, 30, false, true),
            (100, 100, 30, true, true),
            (i64::MAX, i64::MIN, 30, false, true),
            (i64::MIN, i64::MAX, 30, false, true),
            (0, 0, -1, false, true),
        ] {
            assert_eq!(
                profile_usage_auth_revalidation_due(now, checked_at, ttl, proactive),
                Ok(due)
            );
        }
    }

    #[test]
    fn auth_source_keeps_usage_over_probe_precedence() {
        use ProfileCachedAuthSource as Source;
        assert_eq!(profile_cached_auth_source(false, false), Ok(Source::None));
        assert_eq!(
            profile_cached_auth_source(true, false),
            Ok(Source::UsageAuth)
        );
        assert_eq!(profile_cached_auth_source(false, true), Ok(Source::Probe));
        assert_eq!(
            profile_cached_auth_source(true, true),
            Ok(Source::UsageAuth)
        );
    }

    #[test]
    fn auth_failure_status_scoring_keeps_existing_higher_score() {
        assert_eq!(profile_auth_failure_next_score(401, 0, 12, 2), Ok(12));
        assert_eq!(profile_auth_failure_next_score(403, 0, 12, 2), Ok(2));
        assert_eq!(profile_auth_failure_next_score(429, 0, 12, 2), Ok(2));
        assert_eq!(profile_auth_failure_next_score(401, 20, 12, 2), Ok(20));
        assert_eq!(
            profile_auth_failure_next_score(401, u32::MAX, 12, 2),
            Ok(u32::MAX)
        );
    }
}
