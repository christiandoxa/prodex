use crate::MojoError;

mod level;
mod pointers;
pub use level::classify_log_level;
use pointers::{mutable_pointer_address, pointer_address};

const _: () = assert!(std::mem::size_of::<usize>() == std::mem::size_of::<u64>());

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct LogStringView {
    ptr: u64,
    len: u64,
}

unsafe extern "C" {
    fn prodex_mojo_chain_log_render_v1(
        abi_version: i64,
        operation: i64,
        request_id: u64,
        websocket_session: u64,
        text_address: u64,
        text_count: i64,
        presence: u64,
        output_address: u64,
        output_capacity: i64,
        written_address: u64,
    ) -> i64;
}

pub const CHAIN_LOG_RETRIED_OWNER: i64 = 0;
pub const CHAIN_LOG_DEAD_UPSTREAM: i64 = 1;

#[derive(Debug, Clone, Copy)]
pub struct ChainLogRenderInput<'a> {
    pub operation: i64,
    pub request_id: u64,
    pub transport: &'a str,
    pub route: &'a str,
    pub websocket_session: Option<u64>,
    pub profile: &'a str,
    pub previous_response_id: Option<&'a str>,
    pub reason: &'a str,
    pub via: Option<&'a str>,
    pub detail: &'a str,
    pub detail_present: bool,
}

pub fn render_chain_log(input: ChainLogRenderInput<'_>) -> Result<String, MojoError> {
    if !(CHAIN_LOG_RETRIED_OWNER..=CHAIN_LOG_DEAD_UPSTREAM).contains(&input.operation) {
        return Err(MojoError::InvalidInput);
    }
    let values = [
        input.transport,
        input.route,
        input.profile,
        input.previous_response_id.unwrap_or_default(),
        input.reason,
        input.via.unwrap_or_default(),
        input.detail,
    ];
    let views = values.map(|value| LogStringView {
        ptr: value.as_ptr() as usize as u64,
        len: value.len() as u64,
    });
    let capacity = values.iter().try_fold(512_usize, |capacity, value| {
        capacity
            .checked_add(value.len())
            .ok_or(MojoError::InvalidInput)
    })?;
    let mut output = vec![0_u8; capacity];
    let mut written = -1_i64;
    let mut presence = u64::from(input.websocket_session.is_some());
    presence |= u64::from(input.previous_response_id.is_some()) << 1;
    presence |= u64::from(input.via.is_some()) << 2;
    presence |= u64::from(input.detail_present) << 3;
    let status = unsafe {
        prodex_mojo_chain_log_render_v1(
            1,
            input.operation,
            input.request_id,
            input.websocket_session.unwrap_or_default(),
            views.as_ptr() as usize as u64,
            i64::try_from(views.len()).map_err(|_| MojoError::InvalidInput)?,
            presence,
            output.as_mut_ptr() as usize as u64,
            i64::try_from(output.len()).map_err(|_| MojoError::InvalidInput)?,
            (&mut written as *mut i64) as usize as u64,
        )
    };
    match status {
        0 => {}
        1 => return Err(MojoError::InvalidInput),
        2 => return Err(MojoError::Capacity),
        4 => return Err(MojoError::AbiMismatch),
        _ => return Err(MojoError::InvalidOutput),
    }
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > output.len() {
        return Err(MojoError::InvalidOutput);
    }
    String::from_utf8(output[..written].to_vec()).map_err(|_| MojoError::InvalidOutput)
}

pub fn self_test() -> bool {
    classify_log_level("level=error") == Ok(Some("error"))
        && classify_log_level("2026-05-05T00:00:00Z info heartbeat") == Ok(Some("info"))
}
