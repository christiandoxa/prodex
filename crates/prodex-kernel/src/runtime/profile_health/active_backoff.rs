/// Select the latest cutoff that is strictly after the current time.
pub fn profile_active_backoff_max(
    deadlines: impl IntoIterator<Item = i64>,
    now: i64,
) -> Result<Option<i64>, crate::KernelError> {
    let mut latest = None;
    for (index, until) in deadlines.into_iter().enumerate() {
        if index == 1_000_000 {
            return Err(crate::KernelError::Capacity);
        }
        if until > now {
            latest = latest.max(Some(until));
        }
    }
    Ok(latest)
}

pub(super) fn latest_active_deadline(
    deadlines: impl Iterator<Item = i64>,
    now: i64,
) -> Option<i64> {
    deadlines.filter(|&until| until > now).max()
}
