use super::{
    RuntimeProfileInFlightGuard, RuntimeResponsesAttempt, RuntimeRotationProxyShared,
    await_runtime_proxy_async_task, runtime_proxy_log, try_acquire_runtime_profile_inflight_guard,
};
use anyhow::Result;
use std::time::{Duration, Instant};

/// Retry a precommit overload without moving a continuation to another owner.
pub(super) struct BoundOverloadRetry<'a> {
    shared: &'a RuntimeRotationProxyShared,
    profile_name: &'a str,
    request_id: u64,
    hard_affinity: bool,
    previous_response_present: bool,
    started_at: Instant,
    retries: usize,
}

impl<'a> BoundOverloadRetry<'a> {
    pub(super) fn new(
        shared: &'a RuntimeRotationProxyShared,
        profile_name: &'a str,
        request_id: u64,
        hard_affinity: bool,
        previous_response_present: bool,
    ) -> Self {
        Self {
            shared,
            profile_name,
            request_id,
            hard_affinity,
            previous_response_present,
            started_at: Instant::now(),
            retries: 0,
        }
    }

    pub(super) fn retain_or_retry(
        &mut self,
        attempt: Option<RuntimeResponsesAttempt>,
        inflight_guard: &mut Option<RuntimeProfileInFlightGuard>,
    ) -> Result<Option<RuntimeResponsesAttempt>> {
        let Some(attempt) = attempt else {
            return Ok(None);
        };
        if self.maybe_retry(&attempt, inflight_guard)? {
            Ok(None)
        } else {
            Ok(Some(attempt))
        }
    }

    fn maybe_retry(
        &mut self,
        attempt: &RuntimeResponsesAttempt,
        inflight_guard: &mut Option<RuntimeProfileInFlightGuard>,
    ) -> Result<bool> {
        let RuntimeResponsesAttempt::Overloaded { retry_after, .. } = attempt else {
            return Ok(false);
        };
        let Some(delay) = bound_overload_retry_delay(
            self.hard_affinity,
            self.previous_response_present,
            self.retries,
            self.started_at.elapsed(),
            *retry_after,
            self.request_id,
        ) else {
            return Ok(false);
        };
        // Failed payloads can be retained, but must not hold admission capacity.
        drop(inflight_guard.take());
        self.retries += 1;
        runtime_proxy_log(
            self.shared,
            format!(
                "request={} transport=http bound_overload_retry profile={} retry={} delay_ms={} committed=false affinity_preserved=true",
                self.request_id,
                self.profile_name,
                self.retries,
                delay.as_millis(),
            ),
        );
        await_runtime_proxy_async_task(self.shared, "responses_bound_overload_wait", async move {
            tokio::time::sleep(delay).await;
            Ok(())
        })?;
        *inflight_guard = try_acquire_runtime_profile_inflight_guard(
            self.shared,
            self.profile_name,
            "responses_http",
            true,
        )?;
        Ok(inflight_guard.is_some())
    }
}

fn bound_overload_retry_delay(
    hard_affinity: bool,
    previous_response_present: bool,
    retries: usize,
    elapsed: Duration,
    retry_after: Option<Duration>,
    request_id: u64,
) -> Option<Duration> {
    const DEADLINE_MS: u128 = 60_000;
    if !hard_affinity || previous_response_present || retries >= 5 {
        return None;
    }
    let round_up_ms = |duration: Duration| duration.as_nanos().div_ceil(1_000_000);
    let remaining_ms = DEADLINE_MS.checked_sub(round_up_ms(elapsed))?;
    let backoff_ms = (250_u128 << retries) + u128::from(request_id % 251);
    let delay_ms = backoff_ms.max(retry_after.map_or(0, round_up_ms));
    (delay_ms < remaining_ms).then(|| Duration::from_millis(delay_ms as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bound_overload_retry_is_affinity_safe_bounded_and_honors_retry_after() {
        let zero = Duration::ZERO;
        assert_eq!(
            bound_overload_retry_delay(true, true, 0, zero, None, 0),
            None
        );
        assert_eq!(
            bound_overload_retry_delay(false, false, 0, zero, None, 0),
            None
        );
        for (retry, millis) in [250, 500, 1000, 2000, 4000].into_iter().enumerate() {
            assert_eq!(
                bound_overload_retry_delay(true, false, retry, zero, None, 250),
                Some(Duration::from_millis(millis + 250))
            );
        }
        for retries in [5, usize::MAX] {
            assert_eq!(
                bound_overload_retry_delay(true, false, retries, zero, None, 0),
                None
            );
        }
        for elapsed in [
            Duration::from_millis(59_750),
            Duration::from_secs(60),
            Duration::MAX,
        ] {
            assert_eq!(
                bound_overload_retry_delay(true, false, 0, elapsed, None, 0),
                None
            );
        }
        assert_eq!(
            bound_overload_retry_delay(true, false, 0, zero, Some(Duration::from_secs(300)), 0),
            None
        );
        assert_eq!(
            bound_overload_retry_delay(
                true,
                false,
                0,
                zero,
                Some(Duration::from_millis(250) + Duration::from_nanos(1)),
                0
            ),
            Some(Duration::from_millis(251))
        );
    }
}
