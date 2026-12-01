use crate::{MojoError, abi_status as status};

const REDACTION_ABI_VERSION: i64 = 1;
const REDACTION_LOCAL_PLACEHOLDER_EXPANSION: usize = 9;

/// Finding-kind tag used by the local-redaction Mojo ABI.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalInspectionFindingKind {
    EmailAddress = 0,
    PhoneNumber = 1,
    PersonName = 2,
    PhysicalAddress = 3,
    GovernmentId = 4,
    FinancialAccount = 5,
    PaymentCard = 6,
    AccessToken = 7,
    ApiKey = 8,
    PrivateKey = 9,
    Password = 10,
    TenantSensitive = 11,
}

impl LocalInspectionFindingKind {
    fn from_abi_tag(value: i64) -> Result<Self, MojoError> {
        match value {
            0 => Ok(Self::EmailAddress),
            1 => Ok(Self::PhoneNumber),
            2 => Ok(Self::PersonName),
            3 => Ok(Self::PhysicalAddress),
            4 => Ok(Self::GovernmentId),
            5 => Ok(Self::FinancialAccount),
            6 => Ok(Self::PaymentCard),
            7 => Ok(Self::AccessToken),
            8 => Ok(Self::ApiKey),
            9 => Ok(Self::PrivateKey),
            10 => Ok(Self::Password),
            11 => Ok(Self::TenantSensitive),
            _ => Err(MojoError::InvalidOutput),
        }
    }
}

unsafe extern "C" {
    fn prodex_redaction_display_text_mode_v1(
        abi_version: i64,
        input_address: u64,
        input_length: i64,
    ) -> i64;
    fn prodex_redaction_cli_redact_next_v1(
        abi_version: i64,
        input_address: u64,
        input_length: i64,
    ) -> i64;
    fn prodex_redaction_cli_flag_sensitive_v1(
        abi_version: i64,
        input_address: u64,
        input_length: i64,
    ) -> i64;
    fn prodex_redaction_text_snippet_v1(
        abi_version: i64,
        input_address: u64,
        input_length: i64,
        max_chars: u64,
        output_address: u64,
        output_capacity: i64,
        written_address: u64,
    ) -> i64;
    fn prodex_redaction_secret_like_v1(
        abi_version: i64,
        input_address: u64,
        input_length: i64,
        scratch_one_address: u64,
        scratch_two_address: u64,
        output_address: u64,
        capacity: i64,
        written_address: u64,
    ) -> i64;
    fn prodex_redaction_gateway_extra_v1(
        abi_version: i64,
        input_address: u64,
        input_length: i64,
        scratch_address: u64,
        output_address: u64,
        capacity: i64,
        written_address: u64,
    ) -> i64;
    fn prodex_redaction_local_inspection_v1(
        abi_version: i64,
        input_address: u64,
        input_length: i64,
        sensitive_kind: i64,
        output_address: u64,
        output_capacity: i64,
        match_output_address: u64,
        match_capacity: i64,
        match_count_address: u64,
        written_address: u64,
    ) -> i64;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedactionDisplayTextMode {
    Empty,
    Unquoted,
    DebugQuoted,
}

/// Mojo selects the display mode; Rust exclusively owns its Debug formatter.
pub fn redaction_display_text_mode(value: &str) -> Result<RedactionDisplayTextMode, MojoError> {
    let result = unsafe {
        prodex_redaction_display_text_mode_v1(
            REDACTION_ABI_VERSION,
            value.as_ptr() as usize as u64,
            i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
        )
    };
    match result {
        0 => Ok(RedactionDisplayTextMode::Empty),
        1 => Ok(RedactionDisplayTextMode::Unquoted),
        2 => Ok(RedactionDisplayTextMode::DebugQuoted),
        -1 => Err(MojoError::InvalidInput),
        -4 => Err(MojoError::AbiMismatch),
        _ => Err(MojoError::InvalidOutput),
    }
}

/// Decide if this bare CLI flag's next OsString argument must be masked.
pub fn redaction_cli_redact_next(value: &str) -> Result<bool, MojoError> {
    let result = unsafe {
        prodex_redaction_cli_redact_next_v1(
            REDACTION_ABI_VERSION,
            value.as_ptr() as usize as u64,
            i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
        )
    };
    match result {
        0 => Ok(false),
        1 => Ok(true),
        -1 => Err(MojoError::InvalidInput),
        -4 => Err(MojoError::AbiMismatch),
        _ => Err(MojoError::InvalidOutput),
    }
}

/// Decide if an expose command-preview flag carries a sensitive value.
pub fn redaction_cli_flag_sensitive(value: &str) -> Result<bool, MojoError> {
    let result = unsafe {
        prodex_redaction_cli_flag_sensitive_v1(
            REDACTION_ABI_VERSION,
            value.as_ptr() as usize as u64,
            i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
        )
    };
    match result {
        0 => Ok(false),
        1 => Ok(true),
        -1 => Err(MojoError::InvalidInput),
        -4 => Err(MojoError::AbiMismatch),
        _ => Err(MojoError::InvalidOutput),
    }
}

/// Present already-redacted diagnostic content with Mojo-owned Unicode
/// whitespace collapse, empty-marker handling and scalar clipping.
pub fn redaction_text_snippet(value: &str, max_chars: usize) -> Result<String, MojoError> {
    let capacity = value.len().checked_add(4).ok_or(MojoError::Capacity)?;
    let mut output = vec![0_u8; capacity];
    let mut written = -1_i64;
    status(unsafe {
        prodex_redaction_text_snippet_v1(
            REDACTION_ABI_VERSION,
            value.as_ptr() as usize as u64,
            i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
            u64::try_from(max_chars).map_err(|_| MojoError::InvalidInput)?,
            output.as_mut_ptr() as usize as u64,
            i64::try_from(capacity).map_err(|_| MojoError::InvalidInput)?,
            (&mut written as *mut i64) as usize as u64,
        )
    })?;
    output_string(output, written)
}

fn buffer_capacity(input_len: usize) -> Result<usize, MojoError> {
    input_len
        .checked_mul(3)
        .and_then(|value| value.checked_add(32))
        .map(|value| value.max(32))
        .ok_or(MojoError::Capacity)
}

fn output_string(output: Vec<u8>, written: i64) -> Result<String, MojoError> {
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > output.len() {
        return Err(MojoError::InvalidOutput);
    }
    String::from_utf8(output[..written].to_vec()).map_err(|_| MojoError::InvalidOutput)
}

pub fn redact_secret_like_text(value: &str) -> Result<String, MojoError> {
    let capacity = buffer_capacity(value.len())?;
    let mut scratch_one = vec![0_u8; capacity];
    let mut scratch_two = vec![0_u8; capacity];
    let mut output = vec![0_u8; capacity];
    let mut written = 0_i64;
    let result = unsafe {
        prodex_redaction_secret_like_v1(
            REDACTION_ABI_VERSION,
            value.as_ptr() as usize as u64,
            i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
            scratch_one.as_mut_ptr() as usize as u64,
            scratch_two.as_mut_ptr() as usize as u64,
            output.as_mut_ptr() as usize as u64,
            i64::try_from(capacity).map_err(|_| MojoError::InvalidInput)?,
            (&mut written as *mut i64) as usize as u64,
        )
    };
    status(result)?;
    output_string(output, written)
}

fn redact_gateway_extra(value: &str) -> Result<String, MojoError> {
    let capacity = buffer_capacity(value.len())?;
    let mut scratch = vec![0_u8; capacity];
    let mut output = vec![0_u8; capacity];
    let mut written = 0_i64;
    let result = unsafe {
        prodex_redaction_gateway_extra_v1(
            REDACTION_ABI_VERSION,
            value.as_ptr() as usize as u64,
            i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
            scratch.as_mut_ptr() as usize as u64,
            output.as_mut_ptr() as usize as u64,
            i64::try_from(capacity).map_err(|_| MojoError::InvalidInput)?,
            (&mut written as *mut i64) as usize as u64,
        )
    };
    status(result)?;
    output_string(output, written)
}

pub fn redact_gateway_text(value: &str) -> Result<String, MojoError> {
    let redacted = redact_secret_like_text(value)?;
    redact_gateway_extra(&redacted)
}

/// One local detector result, encoded with the stable `FindingKind` ABI tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalInspectionMatch {
    pub start: usize,
    pub end: usize,
    pub kind: LocalInspectionFindingKind,
}

/// Mojo-redacted text and ordered byte ranges from the local inspection scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalInspectionResult {
    pub text: String,
    pub matches: Vec<LocalInspectionMatch>,
}

/// Detects and masks local sensitive text. Mojo owns detector semantics,
/// match ordering, overlap resolution, and replacement; Rust validates ABI
/// records and owns only the returned storage.
pub fn local_inspect_and_redact(
    value: &str,
    sensitive_kind: Option<LocalInspectionFindingKind>,
    max_matches: usize,
) -> Result<LocalInspectionResult, MojoError> {
    let output_capacity = value
        .len()
        .checked_add(
            max_matches
                .checked_mul(REDACTION_LOCAL_PLACEHOLDER_EXPANSION)
                .ok_or(MojoError::Capacity)?,
        )
        .and_then(|capacity| capacity.checked_add(32))
        .ok_or(MojoError::Capacity)?;
    let match_storage_len = max_matches.checked_mul(3).ok_or(MojoError::Capacity)?;
    let mut output = vec![0_u8; output_capacity];
    let mut match_storage = vec![-1_i64; match_storage_len];
    let mut match_count = 0_i64;
    let mut written = 0_i64;
    let result_status = unsafe {
        prodex_redaction_local_inspection_v1(
            REDACTION_ABI_VERSION,
            value.as_ptr() as usize as u64,
            i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
            sensitive_kind.map_or(-1, |kind| kind as i64),
            output.as_mut_ptr() as usize as u64,
            i64::try_from(output_capacity).map_err(|_| MojoError::Capacity)?,
            match_storage.as_mut_ptr() as usize as u64,
            i64::try_from(max_matches).map_err(|_| MojoError::Capacity)?,
            (&mut match_count as *mut i64) as usize as u64,
            (&mut written as *mut i64) as usize as u64,
        )
    };
    status(result_status)?;
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > output.len() {
        return Err(MojoError::InvalidOutput);
    }
    let match_count = usize::try_from(match_count).map_err(|_| MojoError::InvalidOutput)?;
    if match_count > max_matches {
        return Err(MojoError::InvalidOutput);
    }
    let mut matches = Vec::with_capacity(match_count);
    let mut covered_until = 0;
    for record in match_storage[..match_count * 3].as_chunks::<3>().0 {
        let start = usize::try_from(record[0]).map_err(|_| MojoError::InvalidOutput)?;
        let end = usize::try_from(record[1]).map_err(|_| MojoError::InvalidOutput)?;
        let kind = LocalInspectionFindingKind::from_abi_tag(record[2])?;
        if start < covered_until || start >= end || end > value.len() {
            return Err(MojoError::InvalidOutput);
        }
        covered_until = end;
        matches.push(LocalInspectionMatch { start, end, kind });
    }
    Ok(LocalInspectionResult {
        text: String::from_utf8(output[..written].to_vec())
            .map_err(|_| MojoError::InvalidOutput)?,
        matches,
    })
}

#[cfg(test)]
#[path = "redaction/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "redaction/text_snippet_tests.rs"]
mod text_snippet_tests;
