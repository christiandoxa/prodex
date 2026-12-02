use super::{ROUTE_COMPACT, ROUTE_RESPONSES, ROUTE_STANDARD, ROUTE_WEBSOCKET};
use crate::KernelError;

pub const ROUTE_KEY_HEALTH: u8 = 0;
pub const ROUTE_KEY_BAD_PAIRING: u8 = 1;
pub const ROUTE_KEY_SUCCESS_STREAK: u8 = 2;
pub const ROUTE_KEY_PERFORMANCE: u8 = 3;
pub const ROUTE_KEY_CIRCUIT: u8 = 4;
pub const ROUTE_KEY_CIRCUIT_REOPEN: u8 = 5;
pub const ROUTE_KEY_TRANSPORT_BACKOFF: u8 = 6;

const ROUTE_LABELS: [&str; 4] = ["responses", "compact", "websocket", "standard"];
const ROUTE_HEALTH_PREFIX: &str = "__route_health__";
const ROUTE_CIRCUIT_PREFIX: &str = "__route_circuit__";

pub fn route_kind_label(kind: u8) -> Result<&'static str, KernelError> {
    ROUTE_LABELS
        .get(usize::from(kind))
        .copied()
        .ok_or(KernelError::InvalidInput)
}

pub fn route_kind_from_label(label: &str) -> Result<Option<u8>, KernelError> {
    Ok(ROUTE_LABELS
        .iter()
        .position(|&name| name == label)
        .map(|index| index as u8))
}

pub fn route_coupled_kind(kind: u8) -> Result<u8, KernelError> {
    match kind {
        ROUTE_RESPONSES => Ok(ROUTE_WEBSOCKET),
        ROUTE_COMPACT => Ok(ROUTE_STANDARD),
        ROUTE_WEBSOCKET => Ok(ROUTE_RESPONSES),
        ROUTE_STANDARD => Ok(ROUTE_COMPACT),
        _ => Err(KernelError::InvalidInput),
    }
}

pub fn route_key(key_kind: u8, route_kind: u8, profile: &str) -> Result<String, KernelError> {
    let prefix = match key_kind {
        ROUTE_KEY_HEALTH => ROUTE_HEALTH_PREFIX,
        ROUTE_KEY_BAD_PAIRING => "__route_bad_pairing__",
        ROUTE_KEY_SUCCESS_STREAK => "__route_success__",
        ROUTE_KEY_PERFORMANCE => "__route_performance__",
        ROUTE_KEY_CIRCUIT => ROUTE_CIRCUIT_PREFIX,
        ROUTE_KEY_CIRCUIT_REOPEN => "__route_circuit_reopen__",
        ROUTE_KEY_TRANSPORT_BACKOFF => "__route_transport_backoff__",
        _ => return Err(KernelError::InvalidInput),
    };
    let label = route_kind_label(route_kind)?;
    Ok(format!("{prefix}:{label}:{profile}"))
}

pub fn route_key_parts(
    key: &str,
    prefix: &str,
) -> Result<Option<(usize, usize, usize, usize)>, KernelError> {
    Ok(key
        .strip_prefix(prefix)
        .and_then(|tail| tail.find(':'))
        .map(|colon| {
            let route_end = prefix.len() + colon;
            (prefix.len(), route_end, route_end + 1, key.len())
        }))
}

pub fn route_profile_suffix_span(key: &str) -> Result<(usize, usize), KernelError> {
    Ok((key.rfind(':').map_or(0, |colon| colon + 1), key.len()))
}

pub fn route_circuit_health_key(key: &str) -> Result<String, KernelError> {
    Ok(key.replacen(ROUTE_CIRCUIT_PREFIX, ROUTE_HEALTH_PREFIX, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_state_routes_preserve_key_contract() {
        assert_eq!(route_kind_label(0).unwrap(), "responses");
        assert_eq!(route_kind_label(3).unwrap(), "standard");
        assert_eq!(route_kind_from_label("websocket").unwrap(), Some(2));
        assert_eq!(route_kind_from_label("unknown").unwrap(), None);
        assert_eq!(route_coupled_kind(0).unwrap(), 2);
        assert_eq!(route_coupled_kind(1).unwrap(), 3);

        assert_eq!(
            route_key(ROUTE_KEY_HEALTH, 0, "alpha").unwrap(),
            "__route_health__:responses:alpha"
        );
        assert_eq!(
            route_key(ROUTE_KEY_CIRCUIT_REOPEN, 2, "").unwrap(),
            "__route_circuit_reopen__:websocket:"
        );
        assert_eq!(
            route_key_parts("__route_health__:compact:alpha", "__route_health__:").unwrap(),
            Some((17, 24, 25, 30))
        );
        assert_eq!(
            route_key_parts("prefix:route:profile", "prefix:").unwrap(),
            Some((7, 12, 13, 20))
        );
        assert_eq!(route_key_parts("malformed", "prefix:").unwrap(), None);
        assert_eq!(
            route_profile_suffix_span("__route_circuit__:responses:alpha").unwrap(),
            (28, 33)
        );
        assert_eq!(
            route_circuit_health_key("__route_circuit__:responses:alpha").unwrap(),
            "__route_health__:responses:alpha"
        );
        assert_eq!(
            route_circuit_health_key("prefix__route_circuit__middle__route_circuit__").unwrap(),
            "prefix__route_health__middle__route_circuit__"
        );
        assert_eq!(route_circuit_health_key("other:key").unwrap(), "other:key");
        assert_eq!(route_kind_label(4), Err(KernelError::InvalidInput));
        assert_eq!(route_coupled_kind(4), Err(KernelError::InvalidInput));
        assert_eq!(
            route_key(ROUTE_KEY_TRANSPORT_BACKOFF + 1, 0, "alpha"),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(route_key_parts("", "").unwrap(), None);
        assert_eq!(route_profile_suffix_span("").unwrap(), (0, 0));
    }

    #[test]
    fn route_spans_preserve_utf8_bytes_and_distinct_delimiter_roles() {
        let key = "雪:compact:α:β";
        assert_eq!(route_key_parts(key, "雪:"), Ok(Some((4, 11, 12, 17))));
        assert_eq!(route_profile_suffix_span(key), Ok((15, 17)));
        assert_eq!(
            route_key_parts("prefix::", "prefix:"),
            Ok(Some((7, 7, 8, 8)))
        );
    }
}
