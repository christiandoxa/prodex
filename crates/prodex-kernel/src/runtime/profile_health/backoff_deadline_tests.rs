use super::*;

#[test]
fn active_backoff_selection_uses_latest_strictly_active_deadline() {
    assert_eq!(profile_active_backoff_max(&[], 10), Ok(None));
    assert_eq!(profile_active_backoff_max(&[9, 10, 11], 10), Ok(Some(11)));
    assert_eq!(
        profile_active_backoff_max(&[i64::MIN, -1, 0, i64::MAX, i64::MAX - 1], 0),
        Ok(Some(i64::MAX)),
    );
    assert_eq!(profile_active_backoff_max(&[i64::MAX], i64::MAX), Ok(None));
    assert_eq!(profile_active_backoff_max(&[-100, -20], -30), Ok(Some(-20)));
    assert_eq!(profile_active_backoff_max(&[5, 6, 7], 7), Ok(None));
    assert_eq!(
        profile_active_backoff_max(&[11, 11, 10, 9], 10),
        Ok(Some(11))
    );
}

#[test]
fn active_backoff_selection_keeps_batch_bound() {
    let deadlines = vec![11_i64; 1_000_001];
    assert_eq!(
        profile_active_backoff_max(&deadlines[1..], 10),
        Ok(Some(11))
    );
    assert_eq!(
        profile_active_backoff_max(&deadlines, 10),
        Err(crate::KernelError::Capacity),
    );
}
