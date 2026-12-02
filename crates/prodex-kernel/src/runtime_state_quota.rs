use crate::KernelError;
#[path = "runtime_state_quota/snapshot_rebuild.rs"]
mod snapshot_rebuild;
pub use snapshot_rebuild::{
    QuotaSnapshotRebuildPlan, QuotaSnapshotRebuildWindow, quota_snapshot_rebuild_plan,
};

pub const CACHED_MODEL_STANDARD: i64 = 0;
pub const CACHED_MODEL_LUNA: i64 = 1;
pub const CACHED_MODEL_RETIRED: i64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeCacheFreshness {
    Fresh,
    StaleUsable,
    Expired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotUsabilityPlan {
    pub usable: bool,
    pub hold_active: bool,
    pub hold_expired: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProbeUsageSnapshotApplyPlan {
    pub snapshot_should_persist: bool,
    pub blocking_reset_at: Option<i64>,
    pub retry_backoff_until: Option<i64>,
    pub retry_backoff_changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartupProbeRefreshCandidatePlan {
    pub selected: bool,
    pub remaining: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CachedQuotaSummaryKind {
    Unknown,
    Live,
    Snapshot,
    Retired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CachedQuotaSourceKind {
    None,
    Live,
    Snapshot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CachedQuotaSummaryPlan {
    pub summary: CachedQuotaSummaryKind,
    pub source: CachedQuotaSourceKind,
}

/// Inputs for the stable runtime-quota log-field formatter.
pub struct QuotaSummaryLogFields<'a> {
    /// quota pressure-band label.
    pub pressure_band: &'a str,
    /// five-hour window status label.
    pub five_hour_status: &'a str,
    /// Five-hour remaining percentage.
    pub five_hour_remaining: i64,
    /// Five-hour reset timestamp.
    pub five_hour_reset_at: i64,
    /// weekly window status label.
    pub weekly_status: &'a str,
    /// Weekly remaining percentage.
    pub weekly_remaining: i64,
    /// Weekly reset timestamp.
    pub weekly_reset_at: i64,
}

/// Borrowed generic-status comparisons and concrete numeric quota windows.
#[derive(Debug, Clone, Copy)]
pub struct RuntimeQuotaSnapshotCompareFacts {
    pub previous_present: bool,
    pub previous_five_hour_remaining: i64,
    pub previous_five_hour_reset_at: i64,
    pub previous_weekly_remaining: i64,
    pub previous_weekly_reset_at: i64,
    pub next_five_hour_remaining: i64,
    pub next_five_hour_reset_at: i64,
    pub next_weekly_remaining: i64,
    pub next_weekly_reset_at: i64,
    pub five_hour_status_equal: bool,
    pub weekly_status_equal: bool,
    pub plan_type_equal: bool,
    pub previous_checked_at: i64,
    pub now: i64,
    pub touch_interval_seconds: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeQuotaSnapshotComparePlan {
    pub materially_matches: bool,
    pub should_persist: bool,
}

/// Compare normalized quota fields and determine whether the snapshot should be persisted.
pub fn snapshot_compare_plan(
    facts: RuntimeQuotaSnapshotCompareFacts,
    decide_persistence: bool,
) -> Result<RuntimeQuotaSnapshotComparePlan, KernelError> {
    let materially_matches = facts.previous_present
        && facts.previous_five_hour_remaining == facts.next_five_hour_remaining
        && facts.previous_five_hour_reset_at == facts.next_five_hour_reset_at
        && facts.previous_weekly_remaining == facts.next_weekly_remaining
        && facts.previous_weekly_reset_at == facts.next_weekly_reset_at
        && facts.five_hour_status_equal
        && facts.weekly_status_equal
        && facts.plan_type_equal;
    let should_persist = !materially_matches
        || (decide_persistence
            && timestamp_touch_should_persist(
                facts.previous_checked_at,
                facts.now,
                facts.touch_interval_seconds,
            )?);
    Ok(RuntimeQuotaSnapshotComparePlan {
        materially_matches,
        should_persist,
    })
}

pub fn timestamp_touch_should_persist(
    timestamp: i64,
    now: i64,
    persist_interval_seconds: i64,
) -> Result<bool, KernelError> {
    Ok(now.saturating_sub(timestamp) > persist_interval_seconds)
}

pub fn probe_cache_freshness(
    checked_at: i64,
    now: i64,
    fresh_seconds: i64,
    stale_grace_seconds: i64,
) -> Result<ProbeCacheFreshness, KernelError> {
    let age = now.saturating_sub(checked_at);
    Ok(if age <= fresh_seconds {
        ProbeCacheFreshness::Fresh
    } else if age <= stale_grace_seconds {
        ProbeCacheFreshness::StaleUsable
    } else {
        ProbeCacheFreshness::Expired
    })
}

pub fn usage_snapshot_should_retain(
    profile_present: bool,
    checked_at: i64,
    now: i64,
    retention_seconds: i64,
) -> Result<bool, KernelError> {
    Ok(profile_present && checked_at >= now.saturating_sub(retention_seconds))
}

/// One candidate's externally classified freshness/usable observations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartupProbeRefreshObservation {
    pub probe_fresh: bool,
    pub snapshot_usable: bool,
}

/// An entire bounded batch's ordered selection and remaining warm budget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupProbeRefreshBatchPlan {
    pub selected: Vec<bool>,
    pub remaining: usize,
}

pub fn startup_probe_refresh_batch(
    candidates: &[StartupProbeRefreshObservation],
    warm_remaining: usize,
) -> Result<StartupProbeRefreshBatchPlan, KernelError> {
    if candidates.len() > 65_536 || i64::try_from(warm_remaining).is_err() {
        return Err(KernelError::InvalidInput);
    }
    let mut selected = Vec::new();
    selected
        .try_reserve_exact(candidates.len())
        .map_err(|_| KernelError::Capacity)?;
    let mut remaining = warm_remaining;
    selected.extend(candidates.iter().map(|candidate| {
        take_startup_probe(
            candidate.probe_fresh,
            candidate.snapshot_usable,
            &mut remaining,
        )
    }));
    Ok(StartupProbeRefreshBatchPlan {
        selected,
        remaining,
    })
}

pub fn startup_probe_refresh_candidate_plan(
    probe_fresh: bool,
    snapshot_usable: bool,
    remaining: usize,
) -> Result<StartupProbeRefreshCandidatePlan, KernelError> {
    if i64::try_from(remaining).is_err() {
        return Err(KernelError::InvalidInput);
    }
    let mut remaining = remaining;
    let selected = take_startup_probe(probe_fresh, snapshot_usable, &mut remaining);
    Ok(StartupProbeRefreshCandidatePlan {
        selected,
        remaining,
    })
}

fn take_startup_probe(probe_fresh: bool, snapshot_usable: bool, remaining: &mut usize) -> bool {
    let selected = *remaining > 0 && !probe_fresh && !snapshot_usable;
    *remaining -= usize::from(selected);
    selected
}

pub fn snapshot_usability(
    five_hour_exhausted: bool,
    five_hour_reset_at: i64,
    weekly_exhausted: bool,
    weekly_reset_at: i64,
    checked_at: i64,
    now: i64,
    stale_grace_seconds: i64,
) -> Result<SnapshotUsabilityPlan, KernelError> {
    let mut hold_active = false;
    let mut hold_expired = false;
    for (exhausted, reset_at) in [
        (five_hour_exhausted, five_hour_reset_at),
        (weekly_exhausted, weekly_reset_at),
    ] {
        if exhausted && reset_at != i64::MAX {
            hold_active |= reset_at > now;
            hold_expired |= reset_at <= now;
        }
    }
    Ok(SnapshotUsabilityPlan {
        usable: hold_active
            || (!hold_expired && now.saturating_sub(checked_at) <= stale_grace_seconds),
        hold_active,
        hold_expired,
    })
}

pub fn cached_summary_source_plan(
    live_present: bool,
    snapshot_present: bool,
    snapshot_usable: bool,
) -> Result<CachedQuotaSummaryPlan, KernelError> {
    let (summary, source) = if live_present {
        (CachedQuotaSummaryKind::Live, CachedQuotaSourceKind::Live)
    } else if snapshot_present && snapshot_usable {
        (
            CachedQuotaSummaryKind::Snapshot,
            CachedQuotaSourceKind::Snapshot,
        )
    } else {
        (CachedQuotaSummaryKind::Unknown, CachedQuotaSourceKind::None)
    };
    Ok(CachedQuotaSummaryPlan { summary, source })
}

pub fn cached_model_summary_source_plan(
    model_kind: i64,
    live_present: bool,
    snapshot_present: bool,
    snapshot_usable: bool,
    requested_model_present: bool,
    snapshot_model_pair_present: bool,
) -> Result<CachedQuotaSummaryPlan, KernelError> {
    match model_kind {
        CACHED_MODEL_RETIRED => {
            let mut plan =
                cached_summary_source_plan(live_present, snapshot_present, snapshot_usable)?;
            plan.summary = CachedQuotaSummaryKind::Retired;
            Ok(plan)
        }
        CACHED_MODEL_STANDARD | CACHED_MODEL_LUNA => cached_summary_source_plan(
            live_present,
            snapshot_present,
            snapshot_usable && (!requested_model_present || snapshot_model_pair_present),
        ),
        _ => Err(KernelError::InvalidInput),
    }
}

pub fn cached_model_summary_force_unknown(
    model_kind: i64,
    selected_band_exhausted: bool,
) -> Result<bool, KernelError> {
    match model_kind {
        CACHED_MODEL_LUNA => Ok(selected_band_exhausted),
        CACHED_MODEL_STANDARD | CACHED_MODEL_RETIRED => Ok(false),
        _ => Err(KernelError::InvalidInput),
    }
}

pub fn unknown_window_override(
    used_percent_present: bool,
    reset_at: Option<i64>,
) -> Result<Option<i64>, KernelError> {
    Ok((!used_percent_present).then_some(reset_at.unwrap_or(i64::MAX)))
}

/// Format runtime quota log fields in stable order with decimal integers.
pub fn format_quota_summary_log_fields(
    fields: QuotaSummaryLogFields<'_>,
) -> Result<String, KernelError> {
    const MAX_LABEL_BYTES: usize = 64;
    let QuotaSummaryLogFields {
        pressure_band,
        five_hour_status,
        five_hour_remaining,
        five_hour_reset_at,
        weekly_status,
        weekly_remaining,
        weekly_reset_at,
    } = fields;
    if [pressure_band, five_hour_status, weekly_status]
        .iter()
        .any(|label| label.is_empty() || label.len() > MAX_LABEL_BYTES)
    {
        return Err(KernelError::InvalidInput);
    }
    Ok(format!(
        "quota_band={pressure_band} five_hour_status={five_hour_status} \
         five_hour_remaining={five_hour_remaining} five_hour_reset_at={five_hour_reset_at} \
         weekly_status={weekly_status} weekly_remaining={weekly_remaining} weekly_reset_at={weekly_reset_at}"
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn probe_usage_snapshot_apply_plan(
    previous_snapshot_present: bool,
    snapshots_materially_match: bool,
    previous_checked_at: i64,
    previous_retry_backoff_until: Option<i64>,
    blocking_reset_at: Option<i64>,
    quota_blocked: bool,
    now: i64,
    quota_quarantine_fallback_seconds: i64,
    touch_persist_interval_seconds: i64,
) -> Result<ProbeUsageSnapshotApplyPlan, KernelError> {
    let snapshot_should_persist = !previous_snapshot_present
        || !snapshots_materially_match
        || timestamp_touch_should_persist(
            previous_checked_at,
            now,
            touch_persist_interval_seconds,
        )?;
    let blocking_reset_at = blocking_reset_at.filter(|&reset_at| reset_at > now);
    let retry_backoff_until = quota_blocked.then(|| {
        let minimum = blocking_reset_at
            .unwrap_or_else(|| now.saturating_add(quota_quarantine_fallback_seconds));
        previous_retry_backoff_until.map_or(minimum, |previous| previous.max(minimum))
    });
    Ok(ProbeUsageSnapshotApplyPlan {
        snapshot_should_persist,
        blocking_reset_at,
        retry_backoff_until,
        retry_backoff_changed: retry_backoff_until.is_some()
            && retry_backoff_until != previous_retry_backoff_until,
    })
}

#[cfg(test)]
#[path = "../tests/src/runtime_state_quota/tests.rs"]
mod tests;
