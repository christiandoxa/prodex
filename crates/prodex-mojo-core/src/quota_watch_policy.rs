//! Bounded ABI for quota watch layout, filtering, and snapshot decisions.

use crate::MojoError;

const ABI_VERSION: i64 = 1;

pub const ACTION_UP: i64 = 0;
pub const ACTION_DOWN: i64 = 1;
pub const ACTION_SORT: i64 = 2;
pub const ACTION_FILTER: i64 = 3;
pub const ACTION_UPDATE: i64 = 4;
pub const ACTION_QUIT: i64 = 5;

pub const OUTCOME_CONTINUE: i64 = 0;
pub const OUTCOME_SORT: i64 = 1;
pub const OUTCOME_FILTER: i64 = 2;
pub const OUTCOME_UPDATE: i64 = 3;
pub const OUTCOME_QUIT: i64 = 4;

pub const FILTER_ALL: i64 = 0;
pub const FILTER_OPENAI: i64 = 1;
pub const FILTER_GEMINI: i64 = 2;
pub const FILTER_ANTHROPIC: i64 = 3;
pub const FILTER_COPILOT: i64 = 4;
pub const FILTER_KIRO: i64 = 5;
pub const FILTER_DEEPSEEK: i64 = 6;
pub const FILTER_LOCAL: i64 = 7;
pub const FILTER_AGY: i64 = 8;

pub const SNAPSHOT_OPENAI: i64 = 0;
pub const SNAPSHOT_GEMINI: i64 = 1;
pub const SNAPSHOT_COPILOT: i64 = 2;
pub const SNAPSHOT_EXTERNAL: i64 = 3;
pub const SNAPSHOT_NONE: i64 = 4;

pub const SNAPSHOT_USE_NEXT: i64 = 0;
pub const SNAPSHOT_KEEP_PREVIOUS: i64 = 1;
pub const SNAPSHOT_MERGE_REPORTS: i64 = 2;

unsafe extern "C" {
    fn prodex_quota_watch_filter_matches_v1(
        abi_version: i64,
        filter_kind: i64,
        snapshot_kind: i64,
        auth_address: u64,
        auth_length: i64,
        provider_address: u64,
        provider_length: i64,
        result_address: u64,
    ) -> i64;
    fn prodex_quota_watch_key_action_v1(
        abi_version: i64,
        key_kind: i64,
        char_code: i64,
        control: i64,
        result_address: u64,
    ) -> i64;
    fn prodex_quota_watch_action_v1(
        abi_version: i64,
        action: i64,
        scroll_offset: i64,
        max_scroll_offset: i64,
        output_address: u64,
    ) -> i64;
    fn prodex_quota_watch_merge_v1(
        abi_version: i64,
        previous_kind: i64,
        next_kind: i64,
        output_address: u64,
    ) -> i64;
    fn prodex_quota_watch_preserve_v1(
        abi_version: i64,
        previous_success: i64,
        current_success: i64,
        current_auth_error: i64,
        same_profile: i64,
        same_auth: i64,
        result_address: u64,
    ) -> i64;
}

fn check(status: i64) -> Result<(), MojoError> {
    match status {
        0 => Ok(()),
        1 => Err(MojoError::InvalidInput),
        4 => Err(MojoError::AbiMismatch),
        _ => Err(MojoError::InvalidOutput),
    }
}

fn text_address(value: Option<&str>) -> Result<(u64, i64), MojoError> {
    let Some(value) = value else {
        return Ok((0, 0));
    };
    let length = i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?;
    Ok((value.as_ptr() as usize as u64, length))
}

fn output_bool(value: i64) -> Result<bool, MojoError> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn filter_matches(
    filter_kind: i64,
    snapshot_kind: i64,
    auth_label: &str,
    provider: Option<&str>,
) -> Result<bool, MojoError> {
    let (auth_address, auth_length) = text_address(Some(auth_label))?;
    let (provider_address, provider_length) = text_address(provider)?;
    let mut result = -1_i64;
    check(unsafe {
        prodex_quota_watch_filter_matches_v1(
            ABI_VERSION,
            filter_kind,
            snapshot_kind,
            auth_address,
            auth_length,
            provider_address,
            provider_length,
            (&mut result as *mut i64) as usize as u64,
        )
    })?;
    output_bool(result)
}

pub fn key_action(key_kind: i64, char_code: Option<char>, control: bool) -> Result<i64, MojoError> {
    let mut result = -1_i64;
    check(unsafe {
        prodex_quota_watch_key_action_v1(
            ABI_VERSION,
            key_kind,
            char_code.map_or(0, |value| i64::from(u32::from(value))),
            i64::from(control),
            (&mut result as *mut i64) as usize as u64,
        )
    })?;
    if (-1..=ACTION_QUIT).contains(&result) {
        Ok(result)
    } else {
        Err(MojoError::InvalidOutput)
    }
}

pub fn action(
    action: i64,
    scroll_offset: usize,
    max_scroll_offset: usize,
) -> Result<(i64, usize), MojoError> {
    let scroll_offset = i64::try_from(scroll_offset).map_err(|_| MojoError::InvalidInput)?;
    let max_scroll_offset =
        i64::try_from(max_scroll_offset).map_err(|_| MojoError::InvalidInput)?;
    let mut output = [0_i64; 2];
    check(unsafe {
        prodex_quota_watch_action_v1(
            ABI_VERSION,
            action,
            scroll_offset,
            max_scroll_offset,
            output.as_mut_ptr() as usize as u64,
        )
    })?;
    if !(OUTCOME_CONTINUE..=OUTCOME_QUIT).contains(&output[0]) || output[1] < 0 {
        return Err(MojoError::InvalidOutput);
    }
    Ok((
        output[0],
        usize::try_from(output[1]).map_err(|_| MojoError::InvalidOutput)?,
    ))
}

pub fn merge_plan(previous_kind: i64, next_kind: i64) -> Result<i64, MojoError> {
    let mut result = -1_i64;
    check(unsafe {
        prodex_quota_watch_merge_v1(
            ABI_VERSION,
            previous_kind,
            next_kind,
            (&mut result as *mut i64) as usize as u64,
        )
    })?;
    if matches!(
        result,
        SNAPSHOT_USE_NEXT | SNAPSHOT_KEEP_PREVIOUS | SNAPSHOT_MERGE_REPORTS
    ) {
        Ok(result)
    } else {
        Err(MojoError::InvalidOutput)
    }
}

pub fn preserve_report(
    previous_success: bool,
    current_success: bool,
    current_auth_error: bool,
    same_profile: bool,
    same_auth: bool,
) -> Result<bool, MojoError> {
    let mut result = -1_i64;
    check(unsafe {
        prodex_quota_watch_preserve_v1(
            ABI_VERSION,
            i64::from(previous_success),
            i64::from(current_success),
            i64::from(current_auth_error),
            i64::from(same_profile),
            i64::from(same_auth),
            (&mut result as *mut i64) as usize as u64,
        )
    })?;
    output_bool(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_watch_filter_action_and_cache_matrix_is_mojo_owned() {
        assert!(filter_matches(FILTER_OPENAI, SNAPSHOT_OPENAI, "other", None).unwrap());
        assert!(filter_matches(FILTER_OPENAI, SNAPSHOT_NONE, "CHATGPT", None).unwrap());
        assert!(!filter_matches(FILTER_OPENAI, SNAPSHOT_NONE, " chatgpt ", None).unwrap());
        assert!(
            filter_matches(
                FILTER_LOCAL,
                SNAPSHOT_EXTERNAL,
                "other",
                Some("LOCAL OPENAI-COMPATIBLE"),
            )
            .unwrap()
        );

        assert_eq!(key_action(2, Some('q'), false).unwrap(), ACTION_QUIT);
        assert_eq!(key_action(2, Some('c'), true).unwrap(), ACTION_QUIT);
        assert_eq!(key_action(3, None, false).unwrap(), ACTION_DOWN);
        assert_eq!(key_action(0, None, false).unwrap(), -1);
        assert_eq!(action(ACTION_UP, 0, 0).unwrap(), (OUTCOME_CONTINUE, 0));
        assert_eq!(action(ACTION_DOWN, 0, 2).unwrap(), (OUTCOME_CONTINUE, 1));
        assert_eq!(action(ACTION_SORT, 2, 2).unwrap().0, OUTCOME_SORT);
        assert_eq!(action(ACTION_QUIT, 2, 2).unwrap().0, OUTCOME_QUIT);
    }

    #[test]
    fn quota_watch_merge_matrix_preserves_active_results() {
        for previous in 0..=3 {
            for next in 0..=3 {
                let expected = match (previous, next) {
                    (1, 1) => SNAPSHOT_MERGE_REPORTS,
                    (1, 3) => SNAPSHOT_KEEP_PREVIOUS,
                    _ => SNAPSHOT_USE_NEXT,
                };
                assert_eq!(merge_plan(previous, next).unwrap(), expected);
            }
        }
        assert!(preserve_report(true, false, false, true, true).unwrap());
        assert!(!preserve_report(true, false, true, true, true).unwrap());
        assert!(!preserve_report(true, true, false, true, true).unwrap());
        assert!(!preserve_report(true, false, false, true, false).unwrap());
    }
}
