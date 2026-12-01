use crate::MojoError;

mod runway;
mod status;
pub use runway::{InfoRunwayEstimate, InfoRunwayObservation, estimate_info_runway};
pub use status::{
    InfoStatusProfileChoice, InfoStatusQuotaGauge, InfoStatusReset, InfoStatusResourceCounters,
    InfoStatusResourceMetrics, InfoStatusRuntimeCandidate, InfoStatusRunway,
    InfoStatusRunwayEstimate, InfoStatusTokenEvent, InfoStatusTokenPlan, format_status_quota_gauge,
    format_status_runway, status_profile_choice, status_profile_indices,
    status_resource_history_values, status_resource_metrics, status_token_plan,
};

const ABI_VERSION: i64 = 1;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct InfoStringView {
    ptr: u64,
    len: u64,
}

unsafe extern "C" {
    fn prodex_terminal_info_render_v1(
        abi_version: i64,
        operation: i64,
        signed_address: u64,
        signed_count: i64,
        unsigned_address: u64,
        unsigned_count: i64,
        text_address: u64,
        text_count: i64,
        presence: u64,
        output_address: u64,
        output_capacity: i64,
        written_address: u64,
    ) -> i64;
}

fn render(
    operation: i64,
    signed: &[i64],
    unsigned: &[u64],
    texts: &[&str],
    presence: u64,
) -> Result<String, MojoError> {
    let views = texts
        .iter()
        .map(|value| {
            Ok(InfoStringView {
                ptr: value.as_ptr() as usize as u64,
                len: u64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
            })
        })
        .collect::<Result<Vec<_>, MojoError>>()?;
    let text_bytes = texts.iter().try_fold(0_usize, |total, value| {
        total
            .checked_add(value.len())
            .ok_or(MojoError::InvalidInput)
    })?;
    let output_extra = match operation {
        status::STATUS_PROFILE_FILTER => unsigned
            .len()
            .checked_mul(21)
            .ok_or(MojoError::InvalidInput)?,
        status::STATUS_TOKEN_PLAN => status::STATUS_HISTORY_LIMIT
            .checked_mul(std::mem::size_of::<u64>())
            .ok_or(MojoError::InvalidInput)?,
        _ => 0,
    };
    let capacity = text_bytes
        .checked_add(4096)
        .and_then(|capacity| capacity.checked_add(output_extra))
        .ok_or(MojoError::InvalidInput)?;
    let word_count = capacity
        .checked_add(std::mem::size_of::<u64>() - 1)
        .ok_or(MojoError::InvalidInput)?
        / std::mem::size_of::<u64>();
    let output_capacity = word_count
        .checked_mul(std::mem::size_of::<u64>())
        .ok_or(MojoError::InvalidInput)?;
    let mut output = vec![0_u64; word_count];
    let mut written = -1_i64;
    let status = unsafe {
        prodex_terminal_info_render_v1(
            ABI_VERSION,
            operation,
            signed.as_ptr() as usize as u64,
            i64::try_from(signed.len()).map_err(|_| MojoError::InvalidInput)?,
            unsigned.as_ptr() as usize as u64,
            i64::try_from(unsigned.len()).map_err(|_| MojoError::InvalidInput)?,
            views.as_ptr() as usize as u64,
            i64::try_from(views.len()).map_err(|_| MojoError::InvalidInput)?,
            presence,
            output.as_mut_ptr().cast::<u8>() as usize as u64,
            i64::try_from(output_capacity).map_err(|_| MojoError::InvalidInput)?,
            (&mut written as *mut i64) as usize as u64,
        )
    };
    match status {
        0 => {}
        1 => return Err(MojoError::InvalidInput),
        3 => return Err(MojoError::Capacity),
        4 => return Err(MojoError::AbiMismatch),
        _ => return Err(MojoError::InvalidOutput),
    }
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > output_capacity {
        return Err(MojoError::InvalidOutput);
    }
    let bytes = unsafe { std::slice::from_raw_parts(output.as_ptr().cast::<u8>(), written) };
    String::from_utf8(bytes.to_vec()).map_err(|_| MojoError::InvalidOutput)
}
