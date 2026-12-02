/// Select the latest cutoff that is strictly after the current time.
pub fn profile_active_backoff_max(
    deadlines: &[i64],
    now: i64,
) -> Result<Option<i64>, crate::KernelError> {
    if deadlines.len() > 1_000_000 {
        return Err(crate::KernelError::Capacity);
    }
    Ok(latest_active_deadline(deadlines.iter().copied(), now))
}

pub(super) fn latest_active_deadline(
    deadlines: impl Iterator<Item = i64>,
    now: i64,
) -> Option<i64> {
    deadlines.filter(|&until| until > now).max()
}
