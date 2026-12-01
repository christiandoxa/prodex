use std::error::Error;
use std::fmt;

const MAX_METRIC_LABEL_BYTES: usize = 128;
const SENSITIVE_KEY_PARTS: [&[u8]; 8] = [
    b"tenant_id",
    b"user_id",
    b"principal_id",
    b"request_id",
    b"call_id",
    b"virtual_key",
    b"api_key",
    b"prompt",
];

#[derive(Clone, PartialEq, Eq)]
pub struct TelemetryAttribute {
    key: String,
    value: String,
}

impl fmt::Debug for TelemetryAttribute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelemetryAttribute")
            .field("key", &self.key)
            .field("value", &"<redacted>")
            .finish()
    }
}

impl TelemetryAttribute {
    pub fn metric_label(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }

    pub fn as_metric_label(&self) -> Result<(&str, &str), TelemetryAttributeError> {
        if !metric_label_key_is_valid(&self.key) {
            return Err(TelemetryAttributeError::InvalidKey);
        }
        if !metric_label_is_graphic(&self.value) || metric_label_value_is_identifier(&self.value) {
            return Err(TelemetryAttributeError::InvalidValue);
        }
        Ok((&self.key, &self.value))
    }
}

fn metric_label_is_graphic(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_METRIC_LABEL_BYTES
        && text.bytes().all(|byte| byte.is_ascii_graphic())
}

fn metric_label_key_is_valid(key: &str) -> bool {
    if !metric_label_is_graphic(key) {
        return false;
    }
    let mut buffer = [0; MAX_METRIC_LABEL_BYTES];
    let normalized = &mut buffer[..key.len()];
    for (destination, byte) in normalized.iter_mut().zip(key.bytes()) {
        *destination = match byte {
            b'-' | b'.' => b'_',
            byte => byte.to_ascii_lowercase(),
        };
    }

    !SENSITIVE_KEY_PARTS
        .iter()
        .any(|needle| normalized.windows(needle.len()).any(|part| part == *needle))
}

fn metric_label_value_is_identifier(value: &str) -> bool {
    let bytes = value.as_bytes();
    match bytes.len() {
        32 => bytes.iter().all(u8::is_ascii_hexdigit),
        36 => bytes.iter().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        }),
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TelemetryAttributeError {
    InvalidKey,
    InvalidValue,
}

impl fmt::Display for TelemetryAttributeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("telemetry metric label is invalid")
    }
}
impl Error for TelemetryAttributeError {}
