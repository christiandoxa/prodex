use super::*;
use std::num::NonZeroUsize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeBrokerAdminError {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
}

impl RuntimeBrokerAdminError {
    pub fn new(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RuntimeBrokerActivationSuccess {
    pub ok: bool,
    pub current_profile: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RuntimeBrokerSessionAffinityReleaseSuccess {
    pub ok: bool,
}

pub fn runtime_broker_admin_not_enabled_error() -> RuntimeBrokerAdminError {
    RuntimeBrokerAdminError::new(
        404,
        "not_found",
        "runtime broker admin endpoint is not enabled for this proxy",
    )
}

pub fn runtime_broker_admin_forbidden_error() -> RuntimeBrokerAdminError {
    RuntimeBrokerAdminError::new(
        403,
        "forbidden",
        "missing or invalid runtime broker admin token",
    )
}

pub fn runtime_broker_validate_admin_token(
    provided_token: Option<&str>,
    expected_token: &RuntimeBrokerSecret,
) -> Result<(), RuntimeBrokerAdminError> {
    if provided_token.is_some_and(|provided| expected_token.matches(provided)) {
        Ok(())
    } else {
        Err(runtime_broker_admin_forbidden_error())
    }
}

pub fn runtime_broker_validate_activation_method(
    method: &str,
) -> Result<(), RuntimeBrokerAdminError> {
    if method == "POST" {
        Ok(())
    } else {
        Err(RuntimeBrokerAdminError::new(
            405,
            "method_not_allowed",
            "runtime broker activation requires POST",
        ))
    }
}

pub fn runtime_broker_validate_session_affinity_release_method(
    method: &str,
) -> Result<(), RuntimeBrokerAdminError> {
    if method == "POST" {
        Ok(())
    } else {
        Err(RuntimeBrokerAdminError::new(
            405,
            "method_not_allowed",
            "runtime broker session affinity release requires POST",
        ))
    }
}

pub fn runtime_broker_validate_session_affinity_release_id(
    session_id: Option<&str>,
) -> Result<String, RuntimeBrokerAdminError> {
    session_id
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= 256)
        .map(str::to_owned)
        .ok_or_else(|| {
            RuntimeBrokerAdminError::new(
                400,
                "invalid_request",
                "runtime broker session affinity release requires a valid session_id",
            )
        })
}

pub fn runtime_broker_validate_activation_profile(
    current_profile: Option<&str>,
) -> Result<String, RuntimeBrokerAdminError> {
    current_profile
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            RuntimeBrokerAdminError::new(
                400,
                "invalid_request",
                "runtime broker activation requires a non-empty current_profile",
            )
        })
}

/// Parse a broker log snapshot cursor and limit from the raw URL query.
/// The first error wins, and subsequent valid duplicates replace earlier values.
pub fn runtime_broker_parse_log_snapshot_query(
    url: &str,
    max_entries: NonZeroUsize,
) -> Result<(u64, usize), RuntimeBrokerAdminError> {
    let max_entries = max_entries.get();
    let mut after = 0;
    let mut limit = max_entries;
    let Some((_, query)) = url.split_once('?') else {
        return Ok((after, limit));
    };
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair
            .split_once('=')
            .ok_or_else(|| invalid_snapshot_query("runtime log snapshot query is malformed"))?;
        match name {
            "after" => {
                after = value.parse().map_err(|_| {
                    invalid_snapshot_query("runtime log snapshot cursor is invalid")
                })?;
            }
            "limit" => {
                let number = value
                    .parse::<u64>()
                    .map_err(|_| invalid_snapshot_query("runtime log snapshot limit is invalid"))?;
                limit = usize::try_from(number)
                    .ok()
                    .filter(|value| (1..=max_entries).contains(value))
                    .ok_or_else(|| {
                        invalid_snapshot_query(
                            "runtime log snapshot limit is outside the supported bound",
                        )
                    })?;
            }
            _ => {}
        }
    }
    Ok((after, limit))
}

fn invalid_snapshot_query(message: &'static str) -> RuntimeBrokerAdminError {
    RuntimeBrokerAdminError::new(400, "invalid_request", message)
}

pub fn runtime_broker_activation_success(
    current_profile: impl Into<String>,
) -> RuntimeBrokerActivationSuccess {
    RuntimeBrokerActivationSuccess {
        ok: true,
        current_profile: current_profile.into(),
    }
}

pub fn runtime_broker_session_affinity_release_success()
-> RuntimeBrokerSessionAffinityReleaseSuccess {
    RuntimeBrokerSessionAffinityReleaseSuccess { ok: true }
}

pub fn runtime_broker_activation_profile_from_json(
    body: &[u8],
) -> Result<String, RuntimeBrokerAdminError> {
    let value = serde_json::from_slice::<serde_json::Value>(body).ok();
    let current_profile = value
        .as_ref()
        .and_then(|value| value.get("current_profile"))
        .and_then(serde_json::Value::as_str);
    runtime_broker_validate_activation_profile(current_profile)
}

pub fn runtime_broker_session_affinity_release_id_from_json(
    body: &[u8],
) -> Result<String, RuntimeBrokerAdminError> {
    let value = serde_json::from_slice::<serde_json::Value>(body).ok();
    let session_id = value
        .as_ref()
        .and_then(|value| value.get("session_id"))
        .and_then(serde_json::Value::as_str);
    runtime_broker_validate_session_affinity_release_id(session_id)
}
