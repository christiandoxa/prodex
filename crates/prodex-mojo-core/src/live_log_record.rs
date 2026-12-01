use crate::json::{JsonNode, transform_json_with_scratch};
use crate::{MojoError, abi_status as status};

const ABI_VERSION: i64 = 1;
const MAX_RECORD_BYTES: usize = 128 * 1024;

const _: () = assert!(std::mem::size_of::<usize>() == std::mem::size_of::<u64>());

unsafe extern "C" {
    fn prodex_live_log_json_projection_v1(
        abi: i64,
        operation: i64,
        flag: i64,
        nodes_address: u64,
        node_count: i64,
        raw_address: u64,
        raw_length: i64,
        scratch_address: u64,
        scratch_count: i64,
        measuring: i64,
        output_address: u64,
        output_capacity: i64,
        metadata_address: u64,
    ) -> i64;
    fn prodex_live_log_compact_json_v1(
        abi_version: i64,
        fields_address: u64,
        field_count: i64,
        output_address: u64,
        output_capacity: i64,
        measuring: i64,
        written_address: u64,
    ) -> i64;
    fn prodex_live_log_record_over_limit_v1(
        abi_version: i64,
        record_length: i64,
        output_address: u64,
    ) -> i64;
    fn prodex_live_log_string_clip_end_v1(
        abi_version: i64,
        input_address: u64,
        input_length: i64,
        output_address: u64,
    ) -> i64;
    fn prodex_live_log_json_plan_v1(
        abi_version: i64,
        serialized_length: i64,
        output_address: u64,
    ) -> i64;
    fn prodex_live_log_plain_text_truncate_v1(
        abi_version: i64,
        input_address: u64,
        input_length: i64,
        output_address: u64,
        output_capacity: i64,
        written_address: u64,
    ) -> i64;
}

fn input_length(length: usize) -> Result<i64, MojoError> {
    i64::try_from(length).map_err(|_| MojoError::InvalidInput)
}

fn pointer_address<T>(pointer: *const T) -> u64 {
    pointer as usize as u64
}

fn mutable_pointer_address<T>(pointer: *mut T) -> u64 {
    pointer as usize as u64
}

/// Whether a live-log record exceeds the Mojo-owned record limit.
pub fn record_exceeds_bound(length: usize) -> Result<bool, MojoError> {
    let mut output = [-1_i64];
    status(unsafe {
        prodex_live_log_record_over_limit_v1(
            ABI_VERSION,
            input_length(length)?,
            mutable_pointer_address(output.as_mut_ptr()),
        )
    })?;
    match output[0] {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(MojoError::InvalidOutput),
    }
}

/// Returns Mojo's UTF-8-safe nested-string prefix boundary.
pub fn nested_string_clip_end(value: &str) -> Result<usize, MojoError> {
    let mut output = [-1_i64];
    status(unsafe {
        prodex_live_log_string_clip_end_v1(
            ABI_VERSION,
            pointer_address(value.as_ptr()),
            input_length(value.len())?,
            mutable_pointer_address(output.as_mut_ptr()),
        )
    })?;
    let end = usize::try_from(output[0]).map_err(|_| MojoError::InvalidOutput)?;
    if end > value.len() || !value.is_char_boundary(end) {
        return Err(MojoError::InvalidOutput);
    }
    Ok(end)
}

/// Render compact live-log JSON from existing Serde-canonical raw field
/// values. Key ordering, omission and truncation-marker formatting belong
/// entirely to compiled Mojo; caller keeps the values and their lifetimes.
pub fn compact_json_metadata(
    event: Option<&str>,
    pid: Option<&str>,
    timestamp: Option<&str>,
) -> Result<String, MojoError> {
    let mut fields = [0_u64; 9];
    for (index, raw) in [event, pid, timestamp].into_iter().enumerate() {
        if let Some(raw) = raw {
            fields[index * 3] = 1;
            fields[index * 3 + 1] = pointer_address(raw.as_ptr());
            fields[index * 3 + 2] =
                u64::try_from(raw.len()).map_err(|_| MojoError::InvalidInput)?;
        }
    }
    let mut written = -1_i64;
    let length_address = mutable_pointer_address(&mut written as *mut i64);
    status(unsafe {
        prodex_live_log_compact_json_v1(
            ABI_VERSION,
            pointer_address(fields.as_ptr()),
            3,
            0,
            0,
            1,
            length_address,
        )
    })?;
    let size = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    let mut output = Vec::new();
    output
        .try_reserve_exact(size)
        .map_err(|_| MojoError::Capacity)?;
    output.resize(size, 0_u8);
    written = -1;
    status(unsafe {
        prodex_live_log_compact_json_v1(
            ABI_VERSION,
            pointer_address(fields.as_ptr()),
            3,
            mutable_pointer_address(output.as_mut_ptr()),
            input_length(output.len())?,
            0,
            length_address,
        )
    })?;
    if usize::try_from(written).map_err(|_| MojoError::InvalidOutput)? != size {
        return Err(MojoError::InvalidOutput);
    }
    String::from_utf8(output).map_err(|_| MojoError::InvalidOutput)
}

/// Selected JSON fields to materialize if Mojo chooses compact metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveLogJsonPlan {
    /// Whether the clipped JSON exceeds the live-log record limit.
    pub compact_metadata: bool,
    /// Whether to preserve the top-level `timestamp` value.
    pub timestamp: bool,
    /// Whether to preserve the top-level `pid` value.
    pub pid: bool,
    /// Whether to preserve the top-level `event` value.
    pub event: bool,
}

/// Chooses full JSON or the compact metadata fallback from serialized bytes.
pub fn json_plan(serialized_length: usize) -> Result<LiveLogJsonPlan, MojoError> {
    let mut output = [-1_i64; 4];
    status(unsafe {
        prodex_live_log_json_plan_v1(
            ABI_VERSION,
            input_length(serialized_length)?,
            mutable_pointer_address(output.as_mut_ptr()),
        )
    })?;
    let compact_metadata = match output[0] {
        0 => false,
        1 => true,
        _ => return Err(MojoError::InvalidOutput),
    };
    let mut selected = [false; 3];
    for (index, value) in output[1..].iter().copied().enumerate() {
        selected[index] = match value {
            0 => false,
            1 => true,
            _ => return Err(MojoError::InvalidOutput),
        };
    }
    if selected
        .iter()
        .any(|selected| *selected != compact_metadata)
    {
        return Err(MojoError::InvalidOutput);
    }
    Ok(LiveLogJsonPlan {
        compact_metadata,
        timestamp: selected[0],
        pid: selected[1],
        event: selected[2],
    })
}

/// Truncates oversized plain text and materializes Mojo's marker and newline.
pub fn truncate_plain_text(value: &str) -> Result<String, MojoError> {
    let mut output = vec![0_u8; MAX_RECORD_BYTES];
    let mut written = [-1_i64];
    status(unsafe {
        prodex_live_log_plain_text_truncate_v1(
            ABI_VERSION,
            pointer_address(value.as_ptr()),
            input_length(value.len())?,
            output.as_mut_ptr() as usize as u64,
            input_length(output.len())?,
            mutable_pointer_address(written.as_mut_ptr()),
        )
    })?;
    let written = usize::try_from(written[0]).map_err(|_| MojoError::InvalidOutput)?;
    let output = output.get(..written).ok_or(MojoError::InvalidOutput)?;
    String::from_utf8(output.to_vec()).map_err(|_| MojoError::InvalidOutput)
}

/// Serialize one borrowed Serde JSON tree in compiled Mojo, truncating
/// oversized nested string values at Mojo-owned UTF-8-safe byte boundaries.
/// Numeric lexemes are acquired canonically by the host in the raw buffer.
pub fn clipped_json_projection(nodes: &[JsonNode<'_>], raw: &str) -> Result<String, MojoError> {
    let output =
        transform_json_with_scratch(nodes, raw, 0, false, prodex_live_log_json_projection_v1, 1)?
            .ok_or(MojoError::InvalidOutput)?;
    String::from_utf8(output).map_err(|_| MojoError::InvalidOutput)
}

#[cfg(test)]
#[path = "../tests/src/live_log_record/tests.rs"]
mod tests;
