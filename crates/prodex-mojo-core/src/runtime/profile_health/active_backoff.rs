/// Select the latest cutoff that is strictly after the current time.
pub fn profile_active_backoff_max(
    deadlines: &[i64],
    now: i64,
) -> Result<Option<i64>, crate::MojoError> {
    if deadlines.len() > 1_000_000 {
        return Err(crate::MojoError::Capacity);
    }
    Ok(deadlines.iter().copied().filter(|&until| until > now).max())
}
