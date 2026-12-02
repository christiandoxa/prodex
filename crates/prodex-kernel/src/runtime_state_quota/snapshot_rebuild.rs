//! Persisted quota snapshot to usage-window reconstruction policy.
use crate::KernelError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaSnapshotRebuildWindow {
    pub include: bool,
    pub used_percent: i64,
    pub include_reset: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaSnapshotRebuildPlan {
    pub five_hour: QuotaSnapshotRebuildWindow,
    pub weekly: QuotaSnapshotRebuildWindow,
}

/// Status tags are Ready=0, Thin=1, Critical=2, Exhausted=3, Unknown=4.
pub fn quota_snapshot_rebuild_plan(
    [
        five_hour_status,
        five_hour_remaining,
        five_hour_reset_at,
        weekly_status,
        weekly_remaining,
        weekly_reset_at,
    ]: [i64; 6],
) -> Result<QuotaSnapshotRebuildPlan, KernelError> {
    Ok(QuotaSnapshotRebuildPlan {
        five_hour: rebuild_window(five_hour_status, five_hour_remaining, five_hour_reset_at)?,
        weekly: rebuild_window(weekly_status, weekly_remaining, weekly_reset_at)?,
    })
}

fn rebuild_window(
    status: i64,
    remaining: i64,
    reset_at: i64,
) -> Result<QuotaSnapshotRebuildWindow, KernelError> {
    let include = match status {
        0..=3 => true,
        4 => false,
        _ => return Err(KernelError::InvalidInput),
    };
    Ok(QuotaSnapshotRebuildWindow {
        include,
        used_percent: if include {
            100 - remaining.clamp(0, 100)
        } else {
            0
        },
        include_reset: include && reset_at != i64::MAX,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_rebuild_handles_extremes_and_unknown_windows() {
        assert_eq!(
            quota_snapshot_rebuild_plan([0, 60, 3600, 4, i64::MIN, i64::MAX]),
            Ok(QuotaSnapshotRebuildPlan {
                five_hour: QuotaSnapshotRebuildWindow {
                    include: true,
                    used_percent: 40,
                    include_reset: true,
                },
                weekly: QuotaSnapshotRebuildWindow {
                    include: false,
                    used_percent: 0,
                    include_reset: false,
                },
            })
        );
        assert_eq!(
            quota_snapshot_rebuild_plan([3, i64::MIN, i64::MAX, 1, i64::MAX, 2]),
            Ok(QuotaSnapshotRebuildPlan {
                five_hour: QuotaSnapshotRebuildWindow {
                    include: true,
                    used_percent: 100,
                    include_reset: false,
                },
                weekly: QuotaSnapshotRebuildWindow {
                    include: true,
                    used_percent: 0,
                    include_reset: true,
                },
            })
        );
        assert_eq!(
            quota_snapshot_rebuild_plan([5, 0, 0, 0, 0, 0]),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            quota_snapshot_rebuild_plan([0, 0, 0, -1, 0, 0]),
            Err(KernelError::InvalidInput)
        );
    }
}
