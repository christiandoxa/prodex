use crate::KernelError;

use super::{
    ContinuityRouteKind, MAX_CONTINUITY_ROWS, checked_metric_counts, effective_score, route_kind,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrokerPreviousResponseContinuityPlan {
    pub entries: [usize; 4],
    pub failures: [usize; 4],
}

pub fn previous_response_continuity_metrics<'a, I>(
    profile_health: I,
    now: i64,
    decay_seconds: i64,
) -> Result<BrokerPreviousResponseContinuityPlan, KernelError>
where
    I: IntoIterator<Item = (&'a str, u32, i64)>,
{
    let mut entries = [0; 4];
    let mut failures = [0_u64; 4];
    for (position, (key, score, updated_at)) in profile_health.into_iter().enumerate() {
        if position == MAX_CONTINUITY_ROWS {
            return Err(KernelError::Capacity);
        }
        let Some((route, _)) = key
            .strip_prefix("__previous_response_not_found__:")
            .and_then(|key| key.split_once(':'))
        else {
            continue;
        };
        let index = match route_kind(route)? {
            ContinuityRouteKind::Unknown => continue,
            ContinuityRouteKind::Responses => 0,
            ContinuityRouteKind::Compact => 1,
            ContinuityRouteKind::Websocket => 2,
            ContinuityRouteKind::Standard => 3,
        };
        let effective = effective_score(score, updated_at, now, decay_seconds)?;
        if effective > 0 {
            entries[index] += 1;
            failures[index] += u64::from(effective);
        }
    }
    Ok(BrokerPreviousResponseContinuityPlan {
        entries,
        failures: checked_metric_counts(failures)?,
    })
}
