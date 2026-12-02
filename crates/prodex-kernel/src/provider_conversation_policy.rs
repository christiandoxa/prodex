//! Borrowed provider-cache facts and checked plans; JSON and synchronization stay with the host.
use crate::KernelError;

/// A cache entry in ascending, unique storage-key order.
#[derive(Clone, Copy)]
pub struct ConversationEntry<'a> {
    pub key: &'a str,
    pub sequence: u64,
    pub estimated_bytes: usize,
}

/// Complete retention decisions, indexed by the original entry order.
#[derive(Debug, PartialEq, Eq)]
pub struct ConversationRetention {
    pub keep: Vec<bool>,
    pub keep_incoming: bool,
    pub next_sequence: u64,
    pub estimated_bytes: usize,
}

const MAX_ENTRIES: usize = 2_048;
const MAX_SCOPE_ENTRIES: usize = 256;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const SCOPED_KEY_PREFIX: &str = "\0prodex:";

fn validate_entry_order(entries: &[ConversationEntry<'_>]) -> Result<(), KernelError> {
    if entries.len() > MAX_ENTRIES || entries.windows(2).any(|pair| pair[0].key >= pair[1].key) {
        return Err(KernelError::InvalidInput);
    }
    Ok(())
}

fn in_scope(key: &str, scope: Option<&str>) -> bool {
    match scope {
        Some(prefix) => key.starts_with(prefix),
        None => !key.starts_with(SCOPED_KEY_PREFIX),
    }
}

/// Calls the opaque predicate only for in-scope entries, in original key order.
pub fn latest_matching(
    entries: &[ConversationEntry<'_>],
    scope: Option<&str>,
    mut predicate: impl FnMut(usize) -> bool,
) -> Result<Option<usize>, KernelError> {
    validate_entry_order(entries)?;
    Ok(entries
        .iter()
        .enumerate()
        .filter(|(position, entry)| in_scope(entry.key, scope) && predicate(*position))
        .max_by_key(|(_, entry)| entry.sequence)
        .map(|(position, _)| position))
}

/// Plans replacement, oversize rejection, per-scope eviction and global retention atomically.
pub fn retention_plan(
    entries: &[ConversationEntry<'_>],
    scope: Option<&str>,
    incoming_key: &str,
    incoming_bytes: usize,
    next_sequence: u64,
) -> Result<ConversationRetention, KernelError> {
    validate_entry_order(entries)?;
    let mut total = entries.iter().try_fold(0, |total, entry| {
        if entry.sequence > next_sequence || entry.estimated_bytes > MAX_BYTES - total {
            return Err(KernelError::InvalidInput);
        }
        Ok(total + entry.estimated_bytes)
    })?;

    let mut keep = vec![true; entries.len()];
    let mut live_count = entries.len();
    if let Ok(position) = entries.binary_search_by(|entry| entry.key.cmp(incoming_key)) {
        keep[position] = false;
        total -= entries[position].estimated_bytes;
        live_count -= 1;
    }
    if incoming_bytes > MAX_BYTES {
        return Ok(ConversationRetention {
            keep,
            keep_incoming: false,
            next_sequence,
            estimated_bytes: total,
        });
    }

    let next_sequence = next_sequence.saturating_add(1);
    let incoming = ConversationEntry {
        key: incoming_key,
        sequence: next_sequence,
        estimated_bytes: incoming_bytes,
    };
    let mut scope_count = entries
        .iter()
        .zip(&keep)
        .filter(|(entry, kept)| **kept && in_scope(entry.key, scope))
        .count()
        + usize::from(in_scope(incoming_key, scope));
    keep.push(true);
    total += incoming_bytes;
    live_count += 1;
    if scope_count > MAX_SCOPE_ENTRIES || live_count > MAX_ENTRIES || total > MAX_BYTES {
        let mut oldest = entries
            .iter()
            .copied()
            .chain(std::iter::once(incoming))
            .enumerate()
            .collect::<Vec<_>>();
        oldest.sort_unstable_by_key(|(_, entry)| (entry.sequence, entry.key));

        for &(position, entry) in &oldest {
            if scope_count <= MAX_SCOPE_ENTRIES {
                break;
            }
            if keep[position] && in_scope(entry.key, scope) {
                keep[position] = false;
                total -= entry.estimated_bytes;
                scope_count -= 1;
                live_count -= 1;
            }
        }
        for (position, entry) in oldest {
            if live_count <= MAX_ENTRIES && total <= MAX_BYTES {
                break;
            }
            if keep[position] {
                keep[position] = false;
                total -= entry.estimated_bytes;
                live_count -= 1;
            }
        }
    }
    let keep_incoming = keep[entries.len()];
    keep.truncate(entries.len());
    Ok(ConversationRetention {
        keep,
        keep_incoming,
        next_sequence,
        estimated_bytes: total,
    })
}

#[cfg(test)]
#[path = "provider_conversation_policy_tests.rs"]
mod tests;
