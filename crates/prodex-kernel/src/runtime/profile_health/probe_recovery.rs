//! Decide which local backoffs a verified probe may retire.
use crate::KernelError;

#[derive(Clone, Copy, Debug, Default)]
pub struct ProfileProbeRecoveryInput {
    pub authenticated_success: bool,
    pub same_credentials: bool,
    pub probe_started_at: i64,
    pub now: i64,
    pub auth_failure: Option<(u32, i64)>,
    pub quota_ready: bool,
    pub previous_checked_at: Option<i64>,
    pub previous_five_hour_exhausted: bool,
    pub previous_five_hour_reset_at: i64,
    pub previous_weekly_exhausted: bool,
    pub previous_weekly_reset_at: i64,
    pub retry_until: Option<i64>,
    pub retry_updated_at_ms: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileProbeRecoveryPlan {
    pub clear_auth_failure: bool,
    pub clear_quota_backoff: bool,
    pub accept_observation: bool,
}

pub fn profile_probe_recovery_plan(
    input: ProfileProbeRecoveryInput,
) -> Result<ProfileProbeRecoveryPlan, KernelError> {
    let started_at = input.probe_started_at;
    let started_at_ms = started_at.max(0).saturating_mul(1000);
    let no_newer_backoff = input
        .retry_updated_at_ms
        .is_none_or(|updated_at_ms| updated_at_ms < started_at_ms);
    let accept_observation = input.authenticated_success
        && input.same_credentials
        && started_at <= input.now
        && input
            .previous_checked_at
            .is_none_or(|checked_at| checked_at <= started_at)
        && (input.retry_until.is_none() || no_newer_backoff);
    let matches_quota_window = input.retry_until.is_some_and(|until| {
        input.previous_five_hour_exhausted && input.previous_five_hour_reset_at == until
            || input.previous_weekly_exhausted && input.previous_weekly_reset_at == until
    });
    Ok(ProfileProbeRecoveryPlan {
        clear_auth_failure: accept_observation
            && input
                .auth_failure
                .is_some_and(|(score, updated_at)| score > 0 && updated_at < started_at),
        clear_quota_backoff: accept_observation
            && input.quota_ready
            && input.previous_checked_at.is_some()
            && matches_quota_window,
        accept_observation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn verified() -> ProfileProbeRecoveryInput {
        ProfileProbeRecoveryInput {
            authenticated_success: true,
            same_credentials: true,
            probe_started_at: 120,
            now: 125,
            auth_failure: Some((12, 100)),
            quota_ready: true,
            previous_checked_at: Some(110),
            previous_five_hour_exhausted: true,
            previous_five_hour_reset_at: 500,
            retry_until: Some(500),
            retry_updated_at_ms: Some(110000),
            ..Default::default()
        }
    }
    #[test]
    fn confirmed_probe_recovers_only_causally_older_matching_backoffs() {
        assert_eq!(
            profile_probe_recovery_plan(verified()).unwrap(),
            ProfileProbeRecoveryPlan {
                clear_auth_failure: true,
                clear_quota_backoff: true,
                accept_observation: true
            }
        );
        for (field, value) in [(0, false), (1, false)] {
            let mut input = verified();
            if field == 0 {
                input.authenticated_success = value;
            } else {
                input.same_credentials = value;
            }
            assert_eq!(
                profile_probe_recovery_plan(input).unwrap(),
                ProfileProbeRecoveryPlan {
                    clear_auth_failure: false,
                    clear_quota_backoff: false,
                    accept_observation: false
                }
            );
        }
        let mut newer = verified();
        newer.auth_failure = Some((12, 120));
        newer.retry_updated_at_ms = Some(120000);
        assert_eq!(
            profile_probe_recovery_plan(newer).unwrap(),
            ProfileProbeRecoveryPlan {
                clear_auth_failure: false,
                clear_quota_backoff: false,
                accept_observation: false
            }
        );
        let mut rate_limit = verified();
        rate_limit.retry_until = Some(501);
        assert!(
            !profile_probe_recovery_plan(rate_limit)
                .unwrap()
                .clear_quota_backoff
        );
        let mut exhausted = verified();
        exhausted.quota_ready = false;
        assert!(
            !profile_probe_recovery_plan(exhausted)
                .unwrap()
                .clear_quota_backoff
        );
        let mut weekly = verified();
        weekly.previous_five_hour_exhausted = false;
        weekly.previous_weekly_exhausted = true;
        weekly.previous_weekly_reset_at = 500;
        assert!(
            profile_probe_recovery_plan(weekly)
                .unwrap()
                .clear_quota_backoff
        );
        let mut future = verified();
        future.probe_started_at = 130;
        assert_eq!(
            profile_probe_recovery_plan(future).unwrap(),
            ProfileProbeRecoveryPlan {
                clear_auth_failure: false,
                clear_quota_backoff: false,
                accept_observation: false
            }
        );
    }
    #[test]
    fn probe_recovery_preserves_millisecond_cutoff_when_clock_saturates() {
        for (started_at, cutoff_ms) in [(-1, 0), (i64::MAX - 1, i64::MAX)] {
            let mut input = verified();
            input.probe_started_at = started_at;
            input.now = started_at;
            input.previous_checked_at = Some(started_at);
            input.auth_failure = Some((12, started_at - 1));
            input.retry_updated_at_ms = Some(cutoff_ms - 1);
            assert_eq!(
                profile_probe_recovery_plan(input),
                Ok(ProfileProbeRecoveryPlan {
                    clear_auth_failure: true,
                    clear_quota_backoff: true,
                    accept_observation: true,
                }),
            );
            input.retry_updated_at_ms = Some(cutoff_ms);
            assert_eq!(
                profile_probe_recovery_plan(input),
                Ok(ProfileProbeRecoveryPlan {
                    clear_auth_failure: false,
                    clear_quota_backoff: false,
                    accept_observation: false,
                }),
            );
        }
    }
}
