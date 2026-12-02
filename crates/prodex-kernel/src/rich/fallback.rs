use crate::KernelError;

mod error_policy;
mod session_usage_limit;
pub use session_usage_limit::runtime_session_usage_limit_marker;

pub const RUNTIME_ERROR_MODE_CODE_QUOTA: i64 = 12;
pub const RUNTIME_ERROR_MODE_CODE_RATE: i64 = 13;
pub const RUNTIME_ERROR_MODE_CODE_OVERLOAD: i64 = 14;
pub const RUNTIME_ERROR_MODE_HTTP: i64 = 0;
pub const RUNTIME_ERROR_MODE_STREAM: i64 = 1;
pub const RUNTIME_ERROR_MODE_JSON_QUOTA: i64 = 2;
pub const RUNTIME_ERROR_MODE_JSON_RATE: i64 = 3;
pub const RUNTIME_ERROR_MODE_JSON_PROFILE: i64 = 4;
pub const RUNTIME_ERROR_MODE_JSON_OVERLOAD: i64 = 5;
pub const RUNTIME_ERROR_MODE_TEXT_QUOTA: i64 = 6;
pub const RUNTIME_ERROR_MODE_TEXT_AUTHORITATIVE_QUOTA: i64 = 7;
pub const RUNTIME_ERROR_MODE_TEXT_RATE: i64 = 8;
pub const RUNTIME_ERROR_MODE_TEXT_PROFILE: i64 = 9;
pub const RUNTIME_ERROR_MODE_TEXT_OVERLOAD: i64 = 10;
pub const RUNTIME_ERROR_MODE_TEXT_WORKSPACE: i64 = 11;
pub const RUNTIME_ERROR_SESSION_USAGE_LIMIT_MAX_BYTES: usize = 67_108_864;
mod previous_response;
mod retry_after;
pub use previous_response::*;
pub use retry_after::*;

/// Identifies the input representation for session usage-limit detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeUsageLimitInputFormat {
    PlainText,
    Json,
}

impl KernelError {
    /// Classifies bounded upstream error data before a response is committed.
    pub fn rich_runtime_error_policy(
        operation: i64,
        status: u16,
        phase: i64,
        body: &[u8],
    ) -> Result<(i64, i64, String), Self> {
        use error_policy::{Class, Mode, default_message, scan_body};
        if !matches!(phase, 0 | 1) {
            return Err(Self::InvalidInput);
        }
        let mode = match operation {
            RUNTIME_ERROR_MODE_HTTP => Mode::Http(status),
            RUNTIME_ERROR_MODE_STREAM => Mode::Stream,
            RUNTIME_ERROR_MODE_JSON_QUOTA => Mode::Json(Class::Quota),
            RUNTIME_ERROR_MODE_JSON_RATE => Mode::Json(Class::Rate),
            RUNTIME_ERROR_MODE_JSON_PROFILE => Mode::Json(Class::Profile),
            RUNTIME_ERROR_MODE_JSON_OVERLOAD => Mode::Json(Class::Overload),
            RUNTIME_ERROR_MODE_TEXT_QUOTA => Mode::Text(Class::Quota),
            RUNTIME_ERROR_MODE_TEXT_AUTHORITATIVE_QUOTA => Mode::AuthoritativeQuota,
            RUNTIME_ERROR_MODE_TEXT_RATE => Mode::Text(Class::Rate),
            RUNTIME_ERROR_MODE_TEXT_PROFILE => Mode::Text(Class::Profile),
            RUNTIME_ERROR_MODE_TEXT_OVERLOAD => Mode::Text(Class::Overload),
            RUNTIME_ERROR_MODE_TEXT_WORKSPACE => Mode::Workspace,
            RUNTIME_ERROR_MODE_CODE_QUOTA => Mode::Code(Class::Quota),
            RUNTIME_ERROR_MODE_CODE_RATE => Mode::Code(Class::Rate),
            RUNTIME_ERROR_MODE_CODE_OVERLOAD => Mode::Code(Class::Overload),
            _ => return Err(Self::InvalidInput),
        };
        let text = if body.len() <= 65_536 {
            std::str::from_utf8(body).unwrap_or_default()
        } else {
            ""
        };
        let Some((class, message)) = scan_body(text, mode) else {
            return Ok((0, 0, String::new()));
        };
        if class == Class::PolicyCapacity {
            return Ok((0, 0, String::new()));
        }
        let action = if phase == 1 {
            0
        } else if matches!(class, Class::Quota | Class::Profile) {
            1
        } else {
            2
        };
        Ok((
            class as i64,
            action,
            message
                .unwrap_or_else(|| default_message(class, status))
                .to_owned(),
        ))
    }
}

#[cfg(test)]
#[path = "fallback/session_usage_limit_tests.rs"]
mod session_usage_limit_tests;
