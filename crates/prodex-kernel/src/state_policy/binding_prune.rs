//! Numeric binding-retention plans. Identifiers and map mutation stay with the host.
use crate::KernelError;

/// Selects the coldest binding indices from numeric retention keys.
/// Widths 2, 9 and 10 represent profile, response and status retention keys.
/// Equal keys retain their original input order. Facts are acquired lazily:
/// the iterator is not advanced when the limit keeps every entry.
pub fn binding_prune_indices<const WIDTH: usize>(
    ranks: impl ExactSizeIterator<Item = [i64; WIDTH]>,
    max_entries: usize,
) -> Result<Vec<usize>, KernelError> {
    let count = ranks.len();
    if !matches!(WIDTH, 2 | 9 | 10) {
        return Err(KernelError::InvalidInput);
    }
    let max_count = usize::try_from(i64::MAX / (WIDTH as i64 * 8)).unwrap_or(usize::MAX);
    if count > max_count {
        return Err(KernelError::InvalidInput);
    }
    if count <= max_entries {
        return Ok(Vec::new());
    }
    let ranks = ranks.collect::<Vec<_>>();
    if ranks.len() != count {
        return Err(KernelError::InvalidInput);
    }

    let mut indices: Vec<_> = (0..count).collect();
    indices.sort_unstable_by_key(|&index| (&ranks[index], index));
    indices.truncate(count - max_entries);
    Ok(indices)
}

#[cfg(test)]
#[path = "binding_prune_tests.rs"]
mod tests;
