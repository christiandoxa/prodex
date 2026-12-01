use super::{ensure_rich_abi, mojo_mut_pointer_address, mojo_pointer_address, view};
use crate::MojoError;

const RUNTIME_DOCTOR_MARKER_ABI_VERSION: i64 = 1;
const RUNTIME_DOCTOR_LOG_VALUE_ABI_VERSION: i64 = 1;
const RUNTIME_DOCTOR_MESSAGE_MARKER_ABI_VERSION: i64 = 1;
const RUNTIME_DOCTOR_REASON_SPLIT_ABI_VERSION: i64 = 1;
const RUNTIME_DOCTOR_REASON_SPLIT_MAX_ROWS: usize = 65_536;
const RUNTIME_DOCTOR_MARKER_SEMANTICS_ABI_VERSION: i64 = 2;
const RUNTIME_DOCTOR_MESSAGE_PARSE_ABI_VERSION: i64 = 2;
unsafe extern "C" {
    fn prodex_mojo_runtime_doctor_marker_known_v1(abi_version: i64, marker: u64, known: u64)
    -> i64;
    fn prodex_mojo_runtime_doctor_reason_spans_v1(
        abi_version: i64,
        input: u64,
        output: u64,
        capacity: i64,
        count: u64,
    ) -> i64;
    fn prodex_mojo_runtime_doctor_log_message_has_marker_v1(
        abi_version: i64,
        message: u64,
        marker: u64,
        result: u64,
    ) -> i64;
    fn prodex_mojo_runtime_doctor_log_value_is_ignored_v1(
        abi_version: i64,
        value: u64,
        is_ignored: u64,
    ) -> i64;
    fn prodex_mojo_runtime_doctor_marker_semantics_v2(
        abi_version: i64,
        marker: u64,
        output: u64,
    ) -> i64;
    fn prodex_mojo_runtime_doctor_parse_message_v2(
        abi_version: i64,
        input_address: u64,
        input_length: i64,
        output_address: u64,
        output_capacity: i64,
    ) -> i64;

}

pub const RUNTIME_DOCTOR_MARKER_PHASE_NONE: i64 = 0;
pub const RUNTIME_DOCTOR_MARKER_PHASE_SELECTION: i64 = 1;
pub const RUNTIME_DOCTOR_MARKER_PHASE_PRE_SEND: i64 = 2;
pub const RUNTIME_DOCTOR_MARKER_PHASE_UPSTREAM: i64 = 3;
pub const RUNTIME_DOCTOR_MARKER_PHASE_COMMIT: i64 = 4;
pub const RUNTIME_DOCTOR_MARKER_PHASE_FAIL: i64 = 5;

pub const RUNTIME_DOCTOR_MARKER_SELECTION_NONE: i64 = 0;
pub const RUNTIME_DOCTOR_MARKER_SELECTION_PICKED: i64 = 1;
pub const RUNTIME_DOCTOR_MARKER_SELECTION_KEPT: i64 = 2;
pub const RUNTIME_DOCTOR_MARKER_SELECTION_SKIPPED: i64 = 3;
pub const RUNTIME_DOCTOR_MARKER_SELECTION_BLOCKED: i64 = 4;

pub const RUNTIME_DOCTOR_MARKER_ROUTE_NONE: i64 = 0;
pub const RUNTIME_DOCTOR_MARKER_ROUTE_SELECTED: i64 = 1;
pub const RUNTIME_DOCTOR_MARKER_ROUTE_SELECTION_SKIP: i64 = 2;
pub const RUNTIME_DOCTOR_MARKER_ROUTE_BLOCKED: i64 = 3;
pub const RUNTIME_DOCTOR_MARKER_ROUTE_HEALTH: i64 = 4;
pub const RUNTIME_DOCTOR_MARKER_ROUTE_TRANSPORT_HEALTH: i64 = 5;
pub const RUNTIME_DOCTOR_MARKER_ROUTE_TRANSPORT_FAILURE: i64 = 6;
pub const RUNTIME_DOCTOR_MARKER_ROUTE_QUOTA: i64 = 7;

pub const RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_NONE: i64 = 0;
pub const RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_ADMISSION: i64 = 1;
pub const RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_AUTH: i64 = 2;
pub const RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_CONTINUATION: i64 = 3;
pub const RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_PERSISTENCE: i64 = 4;
pub const RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_QUOTA: i64 = 5;
pub const RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_TRANSPORT: i64 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeDoctorMarkerSemantics {
    pub timeline_phase: i64,
    pub selection_bucket: i64,
    pub route_action: i64,
    pub failure_class: i64,
}

pub fn runtime_doctor_marker_semantics(
    marker: &str,
) -> Result<RuntimeDoctorMarkerSemantics, MojoError> {
    ensure_rich_abi()?;
    let marker = view(marker);
    let mut output = [0_i64; 4];
    let status = unsafe {
        prodex_mojo_runtime_doctor_marker_semantics_v2(
            RUNTIME_DOCTOR_MARKER_SEMANTICS_ABI_VERSION,
            mojo_pointer_address(&marker),
            mojo_mut_pointer_address(output.as_mut_ptr()),
        )
    };
    if status != 0 {
        return Err(match status {
            1 => MojoError::InvalidInput,
            2 => MojoError::InvalidOutput,
            _ => MojoError::InvalidOutput,
        });
    }
    if !(0..=RUNTIME_DOCTOR_MARKER_PHASE_FAIL).contains(&output[0])
        || !(0..=RUNTIME_DOCTOR_MARKER_SELECTION_BLOCKED).contains(&output[1])
        || !(0..=RUNTIME_DOCTOR_MARKER_ROUTE_QUOTA).contains(&output[2])
        || !(0..=RUNTIME_DOCTOR_MARKER_FAILURE_CLASS_TRANSPORT).contains(&output[3])
    {
        return Err(MojoError::InvalidOutput);
    }
    Ok(RuntimeDoctorMarkerSemantics {
        timeline_phase: output[0],
        selection_bucket: output[1],
        route_action: output[2],
        failure_class: output[3],
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeDoctorMessageFieldRange {
    pub key_start: usize,
    pub key_end: usize,
    pub value_start: usize,
    pub value_end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeDoctorMessageParsePlan {
    pub event: Option<(usize, usize)>,
    pub marker: Option<(usize, usize)>,
    pub fields: Vec<RuntimeDoctorMessageFieldRange>,
}

fn runtime_doctor_message_optional_span(
    message: &str,
    start: i64,
    end: i64,
) -> Result<Option<(usize, usize)>, MojoError> {
    match (start, end) {
        (-1, -1) => Ok(None),
        (start, end) if start >= 0 && end >= start => {
            let start = usize::try_from(start).map_err(|_| MojoError::InvalidOutput)?;
            let end = usize::try_from(end).map_err(|_| MojoError::InvalidOutput)?;
            if end > message.len()
                || !message.is_char_boundary(start)
                || !message.is_char_boundary(end)
            {
                return Err(MojoError::InvalidOutput);
            }
            Ok(Some((start, end)))
        }
        _ => Err(MojoError::InvalidOutput),
    }
}

fn runtime_doctor_message_field_range(
    message: &str,
    values: &[i64],
) -> Result<RuntimeDoctorMessageFieldRange, MojoError> {
    let [key_start, key_end, value_start, value_end] = values else {
        return Err(MojoError::InvalidOutput);
    };
    let key_start = usize::try_from(*key_start).map_err(|_| MojoError::InvalidOutput)?;
    let key_end = usize::try_from(*key_end).map_err(|_| MojoError::InvalidOutput)?;
    let value_start = usize::try_from(*value_start).map_err(|_| MojoError::InvalidOutput)?;
    let value_end = usize::try_from(*value_end).map_err(|_| MojoError::InvalidOutput)?;
    if key_start > key_end
        || value_start > value_end
        || key_end > message.len()
        || value_end > message.len()
        || !message.is_char_boundary(key_start)
        || !message.is_char_boundary(key_end)
        || !message.is_char_boundary(value_start)
        || !message.is_char_boundary(value_end)
    {
        return Err(MojoError::InvalidOutput);
    }
    Ok(RuntimeDoctorMessageFieldRange {
        key_start,
        key_end,
        value_start,
        value_end,
    })
}

pub fn runtime_doctor_parse_message_offsets(
    message: &str,
) -> Result<RuntimeDoctorMessageParsePlan, MojoError> {
    ensure_rich_abi()?;
    const MAX_BYTES: usize = 4 * 1024 * 1024;
    if message.len() > MAX_BYTES {
        return Err(MojoError::InvalidInput);
    }
    let max_fields = message.len().saturating_div(2).saturating_add(1);
    let output_capacity = max_fields
        .checked_mul(4)
        .and_then(|value| value.checked_add(5))
        .ok_or(MojoError::InvalidInput)?;
    let mut output = vec![0_i64; output_capacity];
    let status = unsafe {
        prodex_mojo_runtime_doctor_parse_message_v2(
            RUNTIME_DOCTOR_MESSAGE_PARSE_ABI_VERSION,
            message.as_ptr() as u64,
            i64::try_from(message.len()).map_err(|_| MojoError::InvalidInput)?,
            output.as_mut_ptr() as u64,
            i64::try_from(output.len()).map_err(|_| MojoError::InvalidInput)?,
        )
    };
    if status != 0 {
        return Err(match status {
            1 => MojoError::InvalidInput,
            2 | 3 => MojoError::InvalidOutput,
            4 => MojoError::AbiMismatch,
            _ => MojoError::InvalidOutput,
        });
    }
    let event = runtime_doctor_message_optional_span(message, output[0], output[1])?;
    let marker = runtime_doctor_message_optional_span(message, output[2], output[3])?;
    let field_count = usize::try_from(output[4]).map_err(|_| MojoError::InvalidOutput)?;
    if field_count > max_fields || 5 + field_count * 4 > output.len() {
        return Err(MojoError::InvalidOutput);
    }
    let mut fields = Vec::with_capacity(field_count);
    for index in 0..field_count {
        let base = 5 + index * 4;
        fields.push(runtime_doctor_message_field_range(
            message,
            &output[base..base + 4],
        )?);
    }
    Ok(RuntimeDoctorMessageParsePlan {
        event,
        marker,
        fields,
    })
}

/// Return trimmed, non-placeholder diagnostic reason fields using Mojo UTF-8
/// spans. Rust only copies validated borrowed slices into owned report strings.
pub fn runtime_doctor_split_reason_field(value: &str) -> Result<Vec<String>, MojoError> {
    ensure_rich_abi()?;
    let source = view(value);
    let mut count = -1_i64;
    let status = unsafe {
        prodex_mojo_runtime_doctor_reason_spans_v1(
            RUNTIME_DOCTOR_REASON_SPLIT_ABI_VERSION,
            mojo_pointer_address(&source),
            0,
            0,
            mojo_mut_pointer_address(&mut count),
        )
    };
    if status != 0 {
        return Err(match status {
            1 => MojoError::InvalidInput,
            3 => MojoError::Capacity,
            4 => MojoError::AbiMismatch,
            _ => MojoError::InvalidOutput,
        });
    }
    let count = usize::try_from(count).map_err(|_| MojoError::InvalidOutput)?;
    if count > RUNTIME_DOCTOR_REASON_SPLIT_MAX_ROWS {
        return Err(MojoError::InvalidOutput);
    }
    if count == 0 {
        return Ok(Vec::new());
    }
    let mut spans = vec![0_u64; count * 2];
    let mut written = -1_i64;
    let status = unsafe {
        prodex_mojo_runtime_doctor_reason_spans_v1(
            RUNTIME_DOCTOR_REASON_SPLIT_ABI_VERSION,
            mojo_pointer_address(&source),
            mojo_mut_pointer_address(spans.as_mut_ptr()),
            count as i64,
            mojo_mut_pointer_address(&mut written),
        )
    };
    if status != 0 || written != count as i64 {
        return Err(if status == 3 {
            MojoError::Capacity
        } else {
            MojoError::InvalidOutput
        });
    }
    let mut reasons = Vec::with_capacity(count);
    let mut previous_end = 0;
    for span in spans.as_chunks::<2>().0 {
        let start = usize::try_from(span[0]).map_err(|_| MojoError::InvalidOutput)?;
        let end = usize::try_from(span[1]).map_err(|_| MojoError::InvalidOutput)?;
        if start < previous_end || end <= start {
            return Err(MojoError::InvalidOutput);
        }
        let slice = value.get(start..end).ok_or(MojoError::InvalidOutput)?;
        reasons.push(slice.to_string());
        previous_end = end;
    }
    Ok(reasons)
}

/// Match a complete, punctuation-trimmed whitespace-delimited log marker in Mojo.
pub fn runtime_doctor_log_message_has_marker(
    message: &str,
    marker: &str,
) -> Result<bool, MojoError> {
    ensure_rich_abi()?;
    let message = view(message);
    let marker = view(marker);
    let mut result = -1_i64;
    let status = unsafe {
        prodex_mojo_runtime_doctor_log_message_has_marker_v1(
            RUNTIME_DOCTOR_MESSAGE_MARKER_ABI_VERSION,
            mojo_pointer_address(&message),
            mojo_pointer_address(&marker),
            mojo_mut_pointer_address(&mut result),
        )
    };
    match (status, result) {
        (0, 0) => Ok(false),
        (0, 1) => Ok(true),
        (1, _) => Err(MojoError::InvalidInput),
        _ => Err(MojoError::InvalidOutput),
    }
}

/// Decide whether a parsed runtime-doctor log value is semantically absent.
pub fn runtime_doctor_log_value_is_ignored(value: &str) -> Result<bool, MojoError> {
    ensure_rich_abi()?;
    let value = view(value);
    let mut is_ignored = 0_i64;
    let status = unsafe {
        prodex_mojo_runtime_doctor_log_value_is_ignored_v1(
            RUNTIME_DOCTOR_LOG_VALUE_ABI_VERSION,
            mojo_pointer_address(&value),
            mojo_mut_pointer_address(&mut is_ignored),
        )
    };
    match (status, is_ignored) {
        (0, 0) => Ok(false),
        (0, 1) => Ok(true),
        (1, _) => Err(MojoError::InvalidInput),
        (2, _) => Err(MojoError::InvalidOutput),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn runtime_doctor_marker_known(marker: &str) -> Result<bool, MojoError> {
    ensure_rich_abi()?;
    let marker = view(marker);
    let mut known = 0_i64;
    let status = unsafe {
        prodex_mojo_runtime_doctor_marker_known_v1(
            RUNTIME_DOCTOR_MARKER_ABI_VERSION,
            mojo_pointer_address(&marker),
            mojo_mut_pointer_address(&mut known),
        )
    };
    match (status, known) {
        (0, 0) => Ok(false),
        (0, 1) => Ok(true),
        (1, _) => Err(MojoError::InvalidInput),
        (2, _) => Err(MojoError::InvalidOutput),
        _ => Err(MojoError::InvalidOutput),
    }
}

#[cfg(test)]
#[path = "runtime_doctor_marker_tests.rs"]
mod tests;
