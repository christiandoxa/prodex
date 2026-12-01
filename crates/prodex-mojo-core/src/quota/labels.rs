//! Mojo label result decoding and process-lifetime label caches.
use super::*;

pub(super) fn load_quota_display_label(kind: i64, value: i64) -> Result<String, crate::MojoError> {
    let mut output = [0_u8; QUOTA_DISPLAY_LABEL_MAX_BYTES];
    let mut written = -1_i64;
    let status = unsafe {
        prodex_quota_display_label_v1(
            QUOTA_MODEL_POLICY_ABI_VERSION,
            kind,
            value,
            output.as_mut_ptr() as usize as u64,
            i64::try_from(output.len()).map_err(|_| crate::MojoError::InvalidInput)?,
            (&mut written as *mut i64) as usize as u64,
        )
    };
    quota_model_policy_status(status)?;
    let written = usize::try_from(written).map_err(|_| crate::MojoError::InvalidOutput)?;
    if written > output.len() {
        return Err(crate::MojoError::InvalidOutput);
    }
    String::from_utf8(output[..written].to_vec()).map_err(|_| crate::MojoError::InvalidOutput)
}

pub fn quota_blocked_status_label(kind: i64) -> Result<&'static str, crate::MojoError> {
    use std::sync::OnceLock;

    static LABELS: OnceLock<Result<Vec<String>, crate::MojoError>> = OnceLock::new();
    let kind = usize::try_from(kind)
        .ok()
        .filter(|kind| *kind <= QUOTA_BLOCKED_KIND_FIVE_HOUR as usize)
        .ok_or(crate::MojoError::InvalidInput)?;
    match LABELS.get_or_init(|| {
        (QUOTA_BLOCKED_KIND_NONE..=QUOTA_BLOCKED_KIND_FIVE_HOUR)
            .map(|value| load_quota_display_label(QUOTA_DISPLAY_LABEL_BLOCKED_STATUS, value))
            .collect()
    }) {
        Ok(labels) => labels
            .get(kind)
            .map(String::as_str)
            .ok_or(crate::MojoError::InvalidOutput),
        Err(error) => Err(*error),
    }
}

pub fn quota_usage_auth_sync_source_label(source: i64) -> Result<&'static str, crate::MojoError> {
    use std::sync::OnceLock;

    static LABELS: OnceLock<Result<Vec<String>, crate::MojoError>> = OnceLock::new();
    let source = usize::try_from(source)
        .ok()
        .filter(|source| *source < 2)
        .ok_or(crate::MojoError::InvalidInput)?;
    match LABELS.get_or_init(|| {
        (0_i64..2)
            .map(|value| load_quota_display_label(QUOTA_DISPLAY_LABEL_AUTH_SYNC_SOURCE, value))
            .collect()
    }) {
        Ok(labels) => labels
            .get(source)
            .map(String::as_str)
            .ok_or(crate::MojoError::InvalidOutput),
        Err(error) => Err(*error),
    }
}

pub fn quota_auth_summary_label(kind: i64) -> Result<&'static str, crate::MojoError> {
    use std::sync::OnceLock;

    static LABELS: OnceLock<Result<Vec<String>, crate::MojoError>> = OnceLock::new();
    let kind = usize::try_from(kind)
        .ok()
        .filter(|kind| *kind < 7)
        .ok_or(crate::MojoError::InvalidInput)?;
    match LABELS.get_or_init(|| {
        (0_i64..7)
            .map(|value| load_quota_display_label(QUOTA_DISPLAY_LABEL_AUTH_SUMMARY, value))
            .collect()
    }) {
        Ok(labels) => labels
            .get(kind)
            .map(String::as_str)
            .ok_or(crate::MojoError::InvalidOutput),
        Err(error) => Err(*error),
    }
}
