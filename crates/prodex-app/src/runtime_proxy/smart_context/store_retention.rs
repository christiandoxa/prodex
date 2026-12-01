use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

const MAX_STORES: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ScopeStore {
    pub(super) path: PathBuf,
    pub(super) modified: SystemTime,
    pub(super) bytes: u64,
}

pub(super) fn select_store_removals(
    mut stores: Vec<ScopeStore>,
    now: SystemTime,
    retention: Duration,
    disk_cap: u64,
) -> io::Result<Vec<ScopeStore>> {
    if stores.len() > MAX_STORES {
        return Err(io::Error::other(
            "Smart Context store retention row limit exceeded",
        ));
    }
    let mut total = stores
        .iter()
        .try_fold(0_u64, |sum, store| sum.checked_add(store.bytes))
        .ok_or_else(|| io::Error::other("Smart Context store retention total size overflow"))?;
    stores.sort_by(|left, right| {
        left.modified.cmp(&right.modified).then_with(|| {
            left.path
                .as_os_str()
                .as_encoded_bytes()
                .cmp(right.path.as_os_str().as_encoded_bytes())
        })
    });
    stores.retain(|store| {
        let expired = now.duration_since(store.modified).unwrap_or_default() > retention;
        if !expired && total <= disk_cap {
            return false;
        }
        total -= store.bytes;
        true
    });
    Ok(stores)
}
