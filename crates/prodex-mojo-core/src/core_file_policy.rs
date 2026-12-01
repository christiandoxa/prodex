use crate::MojoError;

const MAX_ENTRIES: usize = 1_048_576;
const MAX_TEXT_BYTES: usize = 1_048_576;

/// Ascending lexical order of raw filename or key bytes, preserving ties by source index.
/// Exact duplicates can be collapsed to their first source index.
pub fn lexical_file_key_order(keys: &[&[u8]], unique: bool) -> Result<Vec<usize>, MojoError> {
    if keys.len() > MAX_ENTRIES {
        return Err(MojoError::InvalidInput);
    }
    let mut indices = Vec::new();
    indices
        .try_reserve_exact(keys.len())
        .map_err(|_| MojoError::Capacity)?;
    indices.extend(0..keys.len());
    indices.sort_unstable_by(|left, right| {
        keys[*left].cmp(keys[*right]).then_with(|| left.cmp(right))
    });
    if unique {
        indices.dedup_by(|right, left| keys[*right] == keys[*left]);
    }
    Ok(indices)
}

fn check_text_bound(text: &str) -> Result<(), MojoError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(MojoError::InvalidInput);
    }
    Ok(())
}

fn decimal_pid(text: &str) -> Option<u32> {
    if text.as_bytes().iter().all(u8::is_ascii_digit) {
        text.parse().ok()
    } else {
        None
    }
}

fn temp_file_pid(name: &str) -> Option<u32> {
    let mut parts = name.strip_suffix(".tmp")?.rsplitn(4, '.');
    let pid = parts.nth(2)?;
    parts.next()?;
    decimal_pid(pid)
}

pub fn owned_root_temp_file_name(name: &str) -> Result<bool, MojoError> {
    check_text_bound(name)?;
    Ok(["state.json.", "runtime-", "update-check.json."]
        .iter()
        .any(|prefix| name.starts_with(prefix)))
}

pub fn root_temp_file_pid(name: &str) -> Result<Option<u32>, MojoError> {
    check_text_bound(name)?;
    Ok(temp_file_pid(name))
}

pub fn stale_root_temp_file_should_remove(
    name: &str,
    modified_epoch_seconds: i64,
    oldest_allowed_epoch_seconds: i64,
    pid_alive: bool,
) -> Result<bool, MojoError> {
    check_text_bound(name)?;
    Ok(!pid_alive
        && (modified_epoch_seconds < oldest_allowed_epoch_seconds || temp_file_pid(name).is_some()))
}

pub fn runtime_proxy_log_file_name_is_owned(name: &str, prefix: &str) -> Result<bool, MojoError> {
    check_text_bound(name)?;
    check_text_bound(prefix)?;
    Ok(name.starts_with(prefix) && name.ends_with(".log"))
}

pub fn login_temp_dir_name_is_owned(name: &str) -> Result<bool, MojoError> {
    check_text_bound(name)?;
    Ok(name.starts_with(".login-"))
}

pub fn stale_login_dir_should_remove(
    modified_epoch_seconds: i64,
    oldest_allowed_epoch_seconds: i64,
) -> Result<bool, MojoError> {
    Ok(modified_epoch_seconds < oldest_allowed_epoch_seconds)
}

pub fn runtime_broker_artifact_key_range(
    name: &str,
    is_dir: bool,
) -> Result<Option<(usize, usize)>, MojoError> {
    const PREFIX: &str = "runtime-broker-";
    check_text_bound(name)?;
    if !name.starts_with(PREFIX) {
        return Ok(None);
    }
    let stem = [".json", ".json.last-good", ".capability"]
        .into_iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .or_else(|| {
            if is_dir {
                name.strip_suffix("-leases")
            } else {
                None
            }
        });
    let Some(stem) = stem else {
        return Ok(None);
    };
    if stem.len() < PREFIX.len() {
        return Err(MojoError::InvalidOutput);
    }
    Ok(Some((PREFIX.len(), stem.len())))
}

pub fn runtime_broker_lease_pid(file_name: &str) -> Result<Option<u32>, MojoError> {
    check_text_bound(file_name)?;
    let pid = file_name.split_once('-').map_or(file_name, |(pid, _)| pid);
    Ok(decimal_pid(pid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_file_policy_preserves_name_and_pid_contracts() {
        assert!(owned_root_temp_file_name("state.json.10.20.1.tmp").unwrap());
        assert!(!owned_root_temp_file_name("other.json.10.20.1.tmp").unwrap());
        assert_eq!(
            root_temp_file_pid("runtime-backoffs.json.999999999.1.0.tmp").unwrap(),
            Some(999_999_999)
        );
        assert_eq!(
            root_temp_file_pid("runtime-backoffs.json.tmp").unwrap(),
            None
        );
        assert!(
            stale_root_temp_file_should_remove(
                "runtime-backoffs.json.999999999.1.0.tmp",
                100,
                50,
                false
            )
            .unwrap()
        );
        assert!(
            !stale_root_temp_file_should_remove(
                "runtime-backoffs.json.999999999.1.0.tmp",
                100,
                50,
                true
            )
            .unwrap()
        );
        assert!(
            runtime_proxy_log_file_name_is_owned("runtime-proxy-1.log", "runtime-proxy-").unwrap()
        );
        assert!(login_temp_dir_name_is_owned(".login-main").unwrap());
        assert!(stale_login_dir_should_remove(99, 100).unwrap());
        assert!(!stale_login_dir_should_remove(100, 100).unwrap());
        assert!(!stale_login_dir_should_remove(101, 100).unwrap());
        assert_eq!(
            runtime_broker_artifact_key_range("runtime-broker-main.json.last-good", false).unwrap(),
            Some((15, 19))
        );
        assert_eq!(
            runtime_broker_lease_pid("1234-main.json").unwrap(),
            Some(1234)
        );
        assert_eq!(runtime_broker_lease_pid("x-main.json").unwrap(), None);
    }
}

#[cfg(test)]
mod lexical_file_key_order_tests {
    use super::*;

    #[test]
    fn lexical_file_key_order_sorts_raw_names_and_stable_duplicates() {
        let keys = [
            "雪".as_bytes(),
            "z".as_bytes(),
            "".as_bytes(),
            "é".as_bytes(),
            "a".as_bytes(),
            "a".as_bytes(),
        ];
        assert_eq!(
            lexical_file_key_order(&keys, false),
            Ok(vec![2, 4, 5, 1, 3, 0])
        );
        assert_eq!(lexical_file_key_order(&keys, true), Ok(vec![2, 4, 1, 3, 0]));
        let non_utf8 = [255_u8, 254];
        let raw = [non_utf8.as_slice(), b"z".as_slice(), b"a".as_slice()];
        assert_eq!(lexical_file_key_order(&raw, true), Ok(vec![2, 1, 0]));
        assert_eq!(lexical_file_key_order(&[], false), Ok(vec![]));
        assert_eq!(lexical_file_key_order(&[], true), Ok(vec![]));
        let keys = (0..1025_u64)
            .rev()
            .map(|x| format!("key-{x:04}"))
            .collect::<Vec<_>>();
        let borrowed = keys.iter().map(String::as_bytes).collect::<Vec<_>>();
        let indices = lexical_file_key_order(&borrowed, true).unwrap();
        assert_eq!(indices.len(), 1025);
        assert_eq!(indices[0], 1024);
        assert_eq!(indices[1024], 0);
        assert!(
            indices
                .windows(2)
                .all(|two| borrowed[two[0]] < borrowed[two[1]])
        );
    }

    #[test]
    fn lexical_file_key_order_rejects_a_batch_above_the_supported_limit() {
        let keys = vec![b"".as_slice(); MAX_ENTRIES + 1];
        assert_eq!(
            lexical_file_key_order(&keys, false),
            Err(MojoError::InvalidInput)
        );
    }
}
