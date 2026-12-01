use super::super::{ensure_rich_abi, mojo_mut_pointer_address};
use super::{SUPER_EXPOSE_ABI_VERSION, SUPER_EXPOSE_MAX_NAME_BYTES};
use crate::MojoError;

unsafe extern "C" {
    fn prodex_mojo_super_expose_tunnel_id_valid_v1(
        abi_version: i64,
        value_address: u64,
        value_length: i64,
        output_address: u64,
    ) -> i64;
}

pub fn super_expose_tunnel_id_valid(value: &str) -> Result<bool, MojoError> {
    ensure_rich_abi()?;
    if value.len() > SUPER_EXPOSE_MAX_NAME_BYTES {
        return Err(MojoError::InvalidInput);
    }
    let mut output = 0_i64;
    let status = unsafe {
        prodex_mojo_super_expose_tunnel_id_valid_v1(
            SUPER_EXPOSE_ABI_VERSION,
            value.as_ptr() as u64,
            i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
            mojo_mut_pointer_address(&mut output),
        )
    };
    if status != 0 {
        return Err(match status {
            1 | 2 => MojoError::InvalidInput,
            4 => MojoError::AbiMismatch,
            _ => MojoError::InvalidOutput,
        });
    }
    match output {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(MojoError::InvalidOutput),
    }
}

/// Select the first compatible official stable version.
/// The returned version borrows its original canonical bytes from the probe text.
/// Inputs are limited to 16 KiB of probe text and a 64-byte stable minimum.
pub fn super_expose_tunnel_supported_version<'a>(
    value: &'a str,
    minimum: &str,
) -> Result<Option<&'a str>, MojoError> {
    if value.len() > 16_384 || minimum.len() > 64 {
        return Err(MojoError::InvalidInput);
    }
    let minimum = stable_version(minimum).ok_or(MojoError::InvalidInput)?;
    // Require one official line with ASCII padding before allowing Unicode trim for selection.
    if !value
        .split('\n')
        .any(|line| official_version_core(line.trim_matches([' ', '\t', '\r', '\n'])).is_some())
    {
        return Ok(None);
    }
    Ok(value
        .split('\n')
        .filter_map(|line| official_version_core(line.trim()))
        .find(|core| stable_version(core).is_some_and(|version| version >= minimum)))
}

fn official_version_core(line: &str) -> Option<&str> {
    let (core, git) = line.split_once('+')?;
    decimal_version_parts(core)?;
    let (sha, repeated_sha) = git.strip_suffix(')')?.split_once(" (git sha: ")?;
    (sha.len() == 40 && sha == repeated_sha && sha.as_bytes().iter().all(u8::is_ascii_hexdigit))
        .then_some(core)
}

fn decimal_version_parts(core: &str) -> Option<[&str; 3]> {
    let mut parts = core.split('.');
    let numbers = [parts.next()?, parts.next()?, parts.next()?];
    if parts.next().is_some()
        || numbers
            .iter()
            .any(|part| part.is_empty() || !part.as_bytes().iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    Some(numbers)
}

fn stable_version(core: &str) -> Option<[u64; 3]> {
    let [major, minor, patch] = decimal_version_parts(core)?;
    let parse = |part: &str| {
        if part.len() > 1 && part.starts_with('0') {
            None
        } else {
            part.parse().ok()
        }
    };
    Some([parse(major)?, parse(minor)?, parse(patch)?])
}

#[cfg(test)]
#[path = "tunnel/tests.rs"]
mod tests;
