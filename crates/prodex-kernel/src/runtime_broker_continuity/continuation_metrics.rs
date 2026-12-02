use crate::KernelError;

use super::{MAX_CONTINUITY_ROWS, checked_metric_counts, stale_verified};

/// One host-observed continuation status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrokerContinuationMetricRow {
    /// Binding kind: response, turn-state, or session ID (`0..=2`).
    pub kind: i64,
    /// Lifecycle state: warm, verified, suspect, or dead (`0..=3`).
    pub state: i64,
    pub failure_count: u32,
    pub not_found_streak: u32,
    pub last_not_found_at: Option<i64>,
    pub last_verified_at: Option<i64>,
    pub last_touched_at: Option<i64>,
}

/// Aggregated continuation lifecycle counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrokerContinuationMetricsPlan {
    pub states: [usize; 4],
    pub failures: [usize; 3],
    pub not_found_streaks: [usize; 3],
    pub stale_verified: [usize; 3],
}

/// Reduce bounded continuation lifecycle observations.
pub fn continuation_metrics(
    rows: impl IntoIterator<Item = BrokerContinuationMetricRow>,
    now: i64,
    stale_verified_seconds: i64,
) -> Result<BrokerContinuationMetricsPlan, KernelError> {
    let mut states = [0; 4];
    let mut failures = [0_u64; 3];
    let mut not_found_streaks = [0_u64; 3];
    let mut stale_counts = [0; 3];
    let mut invalid_row = false;

    for (position, row) in rows.into_iter().enumerate() {
        if position == MAX_CONTINUITY_ROWS {
            return Err(KernelError::Capacity);
        }
        if !(0..=2).contains(&row.kind) || !(0..=3).contains(&row.state) {
            // Preserve the batch capacity error when an oversized input also has a bad row.
            invalid_row = true;
            continue;
        }
        let kind = row.kind as usize;
        states[row.state as usize] += 1;
        failures[kind] += u64::from(row.failure_count);
        not_found_streaks[kind] += u64::from(row.not_found_streak);
        if stale_verified(
            row.state == 1,
            row.last_not_found_at,
            row.last_verified_at,
            row.last_touched_at,
            now,
            stale_verified_seconds,
        )? {
            stale_counts[kind] += 1;
        }
    }
    if invalid_row {
        return Err(KernelError::InvalidInput);
    }
    Ok(BrokerContinuationMetricsPlan {
        states,
        failures: checked_metric_counts(failures)?,
        not_found_streaks: checked_metric_counts(not_found_streaks)?,
        stale_verified: stale_counts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuation_metrics_rejects_unknown_rows_and_preserves_capacity_bound() {
        let row = BrokerContinuationMetricRow {
            kind: 0,
            state: 0,
            failure_count: 0,
            not_found_streak: 0,
            last_not_found_at: None,
            last_verified_at: None,
            last_touched_at: None,
        };
        let invalid_kind = BrokerContinuationMetricRow { kind: 3, ..row };
        let invalid_state = BrokerContinuationMetricRow { state: 9, ..row };
        for invalid in [invalid_kind, invalid_state] {
            assert_eq!(
                continuation_metrics([row, invalid], 100, 10),
                Err(KernelError::InvalidInput),
            );
        }
        let oversized =
            std::iter::once(invalid_kind).chain(std::iter::repeat_n(row, MAX_CONTINUITY_ROWS));
        assert_eq!(
            continuation_metrics(oversized, 100, 10),
            Err(KernelError::Capacity),
        );
    }
}
