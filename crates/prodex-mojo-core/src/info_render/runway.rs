use super::MojoError;

const MAX_RUNWAY_OBSERVATIONS: usize = 4096;
const MAX_PROFILE_BYTES: usize = 65_536;

/// One parsed quota observation used to estimate runway.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InfoRunwayObservation<'a> {
    pub timestamp: i64,
    pub profile: &'a str,
    pub five_hour_remaining: i64,
    pub weekly_remaining: i64,
}

/// Aggregate quota runway.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InfoRunwayEstimate {
    pub burn_per_hour: f64,
    pub observed_profiles: usize,
    pub observed_span_seconds: i64,
    pub exhaust_at: i64,
}

/// Estimate quota exhaustion from bounded, already-parsed runtime observations.
pub fn estimate_info_runway(
    observations: &[InfoRunwayObservation<'_>],
    window: i64,
    current_remaining: i64,
    now: i64,
    minimum_span_seconds: i64,
) -> Result<Option<InfoRunwayEstimate>, MojoError> {
    if !matches!(window, 0 | 1)
        || minimum_span_seconds < 0
        || observations.len() > MAX_RUNWAY_OBSERVATIONS
        || observations
            .iter()
            .any(|observation| observation.profile.len() > MAX_PROFILE_BYTES)
    {
        return Err(MojoError::InvalidInput);
    }
    if current_remaining <= 0 {
        return Ok(Some(InfoRunwayEstimate {
            burn_per_hour: 0.0,
            observed_profiles: 0,
            observed_span_seconds: 0,
            exhaust_at: now,
        }));
    }

    let remaining = |observation: &InfoRunwayObservation<'_>| {
        if window == 0 {
            observation.five_hour_remaining
        } else {
            observation.weekly_remaining
        }
    };
    let mut ordered = observations.to_vec();
    // Equal timestamps retain input order, including observations made across a quota reset.
    ordered.sort_by_key(|observation| (observation.profile, observation.timestamp));
    let mut burn_per_hour = 0.0;
    let mut observed_profiles = 0;
    let mut earliest_timestamp = i64::MAX;
    let mut latest_timestamp = i64::MIN;
    for group in ordered.chunk_by(|left, right| left.profile == right.profile) {
        let [prior @ .., latest] = group else {
            continue;
        };
        let latest_remaining = remaining(latest);
        let mut earliest = latest;
        let mut earliest_remaining = latest_remaining;
        // Stop at the most recent reset. Older windows do not contribute to the rate.
        for observation in prior.iter().rev() {
            let candidate = remaining(observation);
            if candidate < earliest_remaining {
                break;
            }
            earliest = observation;
            earliest_remaining = candidate;
        }
        let burned = earliest_remaining.saturating_sub(latest_remaining);
        let span_seconds = latest.timestamp.saturating_sub(earliest.timestamp);
        if burned > 0 && span_seconds >= minimum_span_seconds {
            burn_per_hour += burned as f64 * 3600.0 / span_seconds as f64;
            observed_profiles += 1;
            earliest_timestamp = earliest_timestamp.min(earliest.timestamp);
            latest_timestamp = latest_timestamp.max(latest.timestamp);
        }
    }

    if observed_profiles == 0 {
        return Ok(None);
    }
    if !burn_per_hour.is_finite() {
        return Err(MojoError::InvalidOutput);
    }
    let seconds = (current_remaining as f64 / burn_per_hour * 3600.0).ceil() as i64;
    Ok(Some(InfoRunwayEstimate {
        burn_per_hour,
        observed_profiles,
        observed_span_seconds: latest_timestamp.saturating_sub(earliest_timestamp),
        exhaust_at: now.saturating_add(seconds),
    }))
}

#[cfg(test)]
mod runway_tests {
    use super::{InfoRunwayEstimate, InfoRunwayObservation, MojoError, estimate_info_runway};

    #[test]
    fn runway_groups_profiles_and_projects_exhaustion() {
        let observations = [
            InfoRunwayObservation {
                timestamp: 0,
                profile: "alpha",
                five_hour_remaining: 100,
                weekly_remaining: 90,
            },
            InfoRunwayObservation {
                timestamp: 600,
                profile: "alpha",
                five_hour_remaining: 50,
                weekly_remaining: 80,
            },
            InfoRunwayObservation {
                timestamp: 0,
                profile: "steady",
                five_hour_remaining: 100,
                weekly_remaining: 100,
            },
            InfoRunwayObservation {
                timestamp: 600,
                profile: "steady",
                five_hour_remaining: 100,
                weekly_remaining: 100,
            },
        ];

        let estimate = estimate_info_runway(&observations, 0, 50, 1_000, 60)
            .unwrap()
            .expect("decreasing profile should produce a runway");
        assert_eq!(estimate.observed_profiles, 1);
        assert_eq!(estimate.observed_span_seconds, 600);
        assert_eq!(estimate.exhaust_at, 1_600);
        assert!((estimate.burn_per_hour - 300.0).abs() < f64::EPSILON);
    }

    #[test]
    fn runway_uses_post_reset_observations_and_retains_timestamp_ties() {
        let observations = [(300, 90), (100, 10), (250, 100), (300, 70), (200, 100)].map(
            |(timestamp, remaining)| InfoRunwayObservation {
                timestamp,
                profile: "alpha",
                five_hour_remaining: 100,
                weekly_remaining: remaining,
            },
        );
        assert_eq!(
            estimate_info_runway(&observations, 1, 30, 900, 10),
            Ok(Some(InfoRunwayEstimate {
                burn_per_hour: 1_080.0,
                observed_profiles: 1,
                observed_span_seconds: 100,
                exhaust_at: 1_000,
            }))
        );
    }

    #[test]
    fn runway_rejects_nonfinite_burn_and_oversized_profile_names() {
        let observations = [100, 50].map(|remaining| InfoRunwayObservation {
            timestamp: 0,
            profile: "alpha",
            five_hour_remaining: remaining,
            weekly_remaining: 0,
        });
        assert_eq!(
            estimate_info_runway(&observations, 0, 50, 100, 0),
            Err(MojoError::InvalidOutput)
        );
        let name = "x".repeat(65_537);
        let invalid = InfoRunwayObservation {
            profile: &name,
            ..observations[0]
        };
        assert_eq!(
            estimate_info_runway(&[invalid], 0, 0, 100, 1),
            Err(MojoError::InvalidInput)
        );
    }

    #[test]
    fn runway_reports_exhaustion_without_observations_and_rejects_bad_window() {
        let estimate = estimate_info_runway(&[], 1, 0, 77, 60)
            .unwrap()
            .expect("exhausted quota is a valid estimate");
        assert_eq!(estimate.exhaust_at, 77);
        assert_eq!(estimate.observed_profiles, 0);
        assert!(estimate_info_runway(&[], 2, 1, 77, 60).is_err());
    }
}
