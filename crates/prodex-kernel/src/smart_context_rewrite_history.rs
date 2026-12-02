//! Stable retention and exact-byte merging for Smart Context history.

use crate::KernelError;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

/// Return the stable chronological positions of the freshest K records.
pub fn smart_context_rewrite_history_positions(
    timestamps: &[u64],
    now_secs: u64,
    ttl_secs: u64,
    limit: usize,
) -> Result<Vec<usize>, KernelError> {
    i64::try_from(limit).map_err(|_| KernelError::InvalidInput)?;
    if limit == 0 {
        return Ok(Vec::new());
    }

    // Keep only the newest K entries. Later original positions win equal timestamps.
    let mut newest = BinaryHeap::with_capacity(timestamps.len().min(limit));
    for (index, &timestamp) in timestamps.iter().enumerate() {
        if timestamp != 0 && now_secs.saturating_sub(timestamp) > ttl_secs {
            continue;
        }
        let candidate = Reverse((timestamp, index));
        if newest.len() < limit {
            newest.push(candidate);
        } else if let Some(mut oldest) = newest.peek_mut()
            && candidate < *oldest
        {
            *oldest = candidate;
        }
    }

    Ok(newest
        .into_sorted_vec()
        .into_iter()
        .rev()
        .map(|Reverse((_, index))| index)
        .collect())
}

/// Keep existing entries and append incoming entries with unseen canonical JSON bytes.
/// Return the final K positions in their original order.
pub fn smart_context_unique_tail_positions(
    existing: &[Vec<u8>],
    incoming: &[Vec<u8>],
    limit: usize,
) -> Result<Vec<usize>, KernelError> {
    let total_count = existing
        .len()
        .checked_add(incoming.len())
        .ok_or(KernelError::InvalidInput)?;
    // Preserve the original bound on the combined history length.
    total_count
        .checked_mul(2)
        .and_then(|count| i64::try_from(count).ok())
        .ok_or(KernelError::InvalidInput)?;
    i64::try_from(limit).map_err(|_| KernelError::InvalidInput)?;
    if limit == 0 {
        return Ok(Vec::new());
    }

    let mut seen: HashSet<&[u8]> = existing.iter().map(Vec::as_slice).collect();
    let mut positions: Vec<_> = (0..existing.len()).collect();
    for (index, value) in incoming.iter().enumerate() {
        if seen.insert(value) {
            positions.push(existing.len() + index);
        }
    }
    positions.drain(..positions.len().saturating_sub(limit));
    Ok(positions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_tail_preserves_existing_duplicates_and_tail_order() {
        let existing = ["a", "a", "b"].map(|value| value.as_bytes().to_vec());
        let incoming = ["a", "c", "c", "d", "b", "e"].map(|value| value.as_bytes().to_vec());
        assert_eq!(
            smart_context_unique_tail_positions(&existing, &incoming, 4),
            Ok(vec![2, 4, 6, 8]),
        );
        assert_eq!(
            smart_context_unique_tail_positions(&existing, &incoming, 10),
            Ok(vec![0, 1, 2, 4, 6, 8]),
        );
        assert_eq!(
            smart_context_unique_tail_positions(&existing, &incoming, 0),
            Ok(vec![]),
        );
        assert_eq!(smart_context_unique_tail_positions(&[], &[], 4), Ok(vec![]));
        assert_eq!(
            smart_context_unique_tail_positions(&[], &[b"\x00".to_vec(), b"\x00".to_vec()], 4),
            Ok(vec![0]),
        );
    }

    #[test]
    fn unique_tail_matches_full_history_equality() {
        for original in [
            vec![],
            vec!["a", "b"],
            vec!["a", "a", "b"],
            vec!["雪", "🧭", "東京"],
        ] {
            for incoming in [
                vec![],
                vec!["a", "b", "a"],
                vec!["雪", "東京", "🧭", "雪"],
                vec!["c", "d", "c", "e", "b", "f", "b"],
            ] {
                let a = original
                    .iter()
                    .map(|value| value.as_bytes().to_vec())
                    .collect::<Vec<_>>();
                let b = incoming
                    .iter()
                    .map(|value| value.as_bytes().to_vec())
                    .collect::<Vec<_>>();
                for limit in [0, 1, 2, 4, 16] {
                    let mut expected = a
                        .iter()
                        .enumerate()
                        .map(|(index, value)| (index, value.clone()))
                        .collect::<Vec<_>>();
                    for (index, value) in b.iter().enumerate() {
                        if !expected.iter().any(|(_, prior)| prior == value) {
                            expected.push((a.len() + index, value.clone()));
                        }
                    }
                    let overflow = expected.len().saturating_sub(limit);
                    expected.drain(0..overflow);
                    assert_eq!(
                        smart_context_unique_tail_positions(&a, &b, limit),
                        Ok(expected.into_iter().map(|(index, _)| index).collect()),
                        "{original:?}/{incoming:?}/{limit}",
                    );
                }
            }
        }
    }

    #[test]
    fn rewrite_history_keeps_newest_k_in_stable_timestamp_order() {
        assert_eq!(
            smart_context_rewrite_history_positions(
                &[0, 99_989, 99_990, 100_001, 99_997, 99_999, 99_997],
                100_000,
                10,
                4,
            ),
            Ok(vec![4, 6, 5, 3]),
        );
        assert_eq!(
            smart_context_rewrite_history_positions(&[10, 10, 10, 10, 10, 10], 10, 100, 3),
            Ok(vec![3, 4, 5]),
        );
        assert_eq!(
            smart_context_rewrite_history_positions(&[0, 100, 101, 99], 100, 0, 2),
            Ok(vec![1, 2]),
        );
        assert_eq!(
            smart_context_rewrite_history_positions(&[1, 2, 3], 100, 0, 4),
            Ok(vec![]),
        );
        assert_eq!(
            smart_context_rewrite_history_positions(&[0, 100, 101, 99], 100, 0, 0),
            Ok(vec![]),
        );
        assert_eq!(
            smart_context_rewrite_history_positions(&[], 100, 5, 4),
            Ok(vec![])
        );
    }

    #[test]
    fn rewrite_history_matches_stable_chronological_sort() {
        for &now in &[0_u64, 1, 99, 100, u64::MAX] {
            for &ttl in &[0_u64, 1, 5, 100, u64::MAX] {
                let history = [0, 1, 4, 4, 5, 89, 99, 100, 100, 101, 120, u64::MAX];
                for limit in [0, 1, 2, 3, 4, 16] {
                    let mut expected = history
                        .iter()
                        .enumerate()
                        .filter(|&(_, &time)| time == 0 || now.saturating_sub(time) <= ttl)
                        .map(|(index, _)| index)
                        .collect::<Vec<_>>();
                    expected.sort_by_key(|&index| history[index]);
                    let drain = expected.len().saturating_sub(limit);
                    expected.drain(0..drain);
                    assert_eq!(
                        smart_context_rewrite_history_positions(&history, now, ttl, limit),
                        Ok(expected),
                        "now={now}/ttl={ttl}/limit={limit}",
                    );
                }
            }
        }
    }

    #[test]
    fn history_selectors_keep_the_limit_range() {
        if let Ok(oversized) = usize::try_from(i64::MAX as u64 + 1) {
            assert_eq!(
                smart_context_rewrite_history_positions(&[1], 1, 1, oversized),
                Err(KernelError::InvalidInput),
            );
            assert_eq!(
                smart_context_unique_tail_positions(&[], &[vec![0]], oversized),
                Err(KernelError::InvalidInput),
            );
        }
    }
}
