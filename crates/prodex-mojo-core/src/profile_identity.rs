mod names;
pub use names::{profile_name_candidate, profile_name_from_email, sanitize_profile_slug};

use crate::MojoError;

const PROFILE_IDENTITY_ABI_VERSION: i64 = 2;
const PROFILE_PRIMARY_PRESENT: i64 = 1;

#[repr(i64)]
#[derive(Clone, Copy)]
enum ProfileIdentityOperation {
    ProfileName = 2,
    ValidateProfileName = 4,
    OtherEmailName = 7,
    SanitizeSlug = 11,
    NameCandidate = 19,
    DefaultApiKeyName = 22,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileNameValidation {
    Valid,
    Empty,
    PathSeparator,
    DotPath,
    InvalidCharacter,
}

unsafe extern "C" {
    fn prodex_mojo_profile_identity_v2(
        abi_version: i64,
        operation: i64,
        primary_address: u64,
        primary_length: i64,
        secondary_address: u64,
        secondary_length: i64,
        flags: i64,
        records_address: u64,
        record_count: i64,
        output_address: u64,
        output_capacity: i64,
        written_address: u64,
        result_address: u64,
    ) -> i64;
}

fn signed(value: usize) -> Result<i64, MojoError> {
    i64::try_from(value).map_err(|_| MojoError::InvalidInput)
}

fn ptr(value: &str) -> u64 {
    value.as_ptr() as usize as u64
}

fn optional_flag(value: Option<&str>, bit: i64) -> i64 {
    if value.is_some() { bit } else { 0 }
}

struct KernelResult {
    output: Vec<u8>,
    written: usize,
    result: i64,
}

fn call_kernel(
    operation: ProfileIdentityOperation,
    primary: &str,
    secondary: &str,
    flags: i64,
    records_address: u64,
    record_count: usize,
    output_capacity: usize,
) -> Result<KernelResult, MojoError> {
    let mut output = vec![0_u8; output_capacity.max(1)];
    let mut written = 0_i64;
    let mut result = 0_i64;
    let status = unsafe {
        prodex_mojo_profile_identity_v2(
            PROFILE_IDENTITY_ABI_VERSION,
            operation as i64,
            ptr(primary),
            signed(primary.len())?,
            ptr(secondary),
            signed(secondary.len())?,
            flags,
            records_address,
            signed(record_count)?,
            output.as_mut_ptr() as usize as u64,
            signed(output.len())?,
            (&mut written as *mut i64) as usize as u64,
            (&mut result as *mut i64) as usize as u64,
        )
    };
    if status != 0 {
        return Err(match status {
            1 => MojoError::InvalidInput,
            2 => MojoError::Capacity,
            4 => MojoError::AbiMismatch,
            _ => MojoError::InvalidOutput,
        });
    }
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > output.len() {
        return Err(MojoError::InvalidOutput);
    }
    Ok(KernelResult {
        output,
        written,
        result,
    })
}

fn string_result(
    operation: ProfileIdentityOperation,
    input: &str,
    minimum_capacity: usize,
) -> Result<String, MojoError> {
    let capacity = input.len().max(minimum_capacity);
    let result = call_kernel(operation, input, "", 0, 0, 0, capacity)?;
    String::from_utf8(result.output[..result.written].to_vec())
        .map_err(|_| MojoError::InvalidOutput)
}

pub fn default_api_key_profile_name(host: Option<&str>) -> Result<String, MojoError> {
    let host_value = host.unwrap_or_default();
    let capacity = host_value
        .len()
        .checked_add("api_key_".len())
        .ok_or(MojoError::InvalidInput)?
        .max("api_key".len());
    let result = call_kernel(
        ProfileIdentityOperation::DefaultApiKeyName,
        host_value,
        "",
        optional_flag(host, PROFILE_PRIMARY_PRESENT),
        0,
        0,
        capacity,
    )?;
    String::from_utf8(result.output[..result.written].to_vec())
        .map_err(|_| MojoError::InvalidOutput)
}

pub fn validate_profile_name(value: &str) -> Result<ProfileNameValidation, MojoError> {
    let result = call_kernel(
        ProfileIdentityOperation::ValidateProfileName,
        value,
        "",
        0,
        0,
        0,
        1,
    )?;
    match result.result {
        0 => Ok(ProfileNameValidation::Valid),
        1 => Ok(ProfileNameValidation::Empty),
        2 => Ok(ProfileNameValidation::PathSeparator),
        3 => Ok(ProfileNameValidation::DotPath),
        4 => Ok(ProfileNameValidation::InvalidCharacter),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn profile_name_looks_email_derived_for_other_email(
    profile_name: &str,
    email: &str,
) -> Result<bool, MojoError> {
    let result = call_kernel(
        ProfileIdentityOperation::OtherEmailName,
        profile_name,
        email,
        0,
        0,
        0,
        email.len().max("profile".len()),
    )?;
    match result.result {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(MojoError::InvalidOutput),
    }
}

#[cfg(test)]
#[path = "profile_identity/tests.rs"]
mod tests;
