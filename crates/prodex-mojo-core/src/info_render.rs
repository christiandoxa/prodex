use crate::MojoError;

mod launch_quota;
mod runway;
mod status;
pub use launch_quota::{
    RuntimeLaunchBlockedSelectedProfilePlan, RuntimeLaunchNoReadyProfilesPlan,
    blocked_selected_runtime_profile_plan, no_ready_runtime_profiles_plan,
};
pub use runway::{InfoRunwayEstimate, InfoRunwayObservation, estimate_info_runway};
pub use status::{
    InfoStatusFields, InfoStatusProfileChoice, InfoStatusQuotaGauge, InfoStatusReset,
    InfoStatusResourceCounters, InfoStatusResourceMetrics, InfoStatusResources,
    InfoStatusRuntimeCandidate, InfoStatusRunway, InfoStatusRunwayEstimate, InfoStatusTokenEvent,
    InfoStatusTokenPlan, format_status_fields, format_status_quota_gauge, format_status_runway,
    status_profile_choice, status_profile_indices, status_resource_history_values,
    status_resource_metrics, status_token_plan,
};

const ABI_VERSION: i64 = 1;
const RUNTIME_LAUNCH_SELECTION: i64 = 11;
const RUNTIME_LAUNCH_WARNING: i64 = 12;
const RUNTIME_PROVIDER_DIRECT: i64 = 13;
const RUNTIME_QUOTA_HINT: i64 = 14;
const HUMAN_BYTES: i64 = 15;
const HUMAN_COUNT: i64 = 16;
const TOKEN_EFFICIENCY: i64 = 17;
const MEMORY_PERCENT: i64 = 18;
const TEXT_SPARKLINE: i64 = 19;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoRuntimeLaunchSelectedProfileStatus<'a> {
    Ready,
    Blocked { blocked_summary: &'a str },
    ProbeFailed { error: &'a str },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoRuntimeLaunchScoredCandidateOutput {
    pub warning: Option<String>,
    pub selection: String,
}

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
    String::from_utf8(render_bytes(operation, signed, unsigned, texts, presence)?)
        .map_err(|_| MojoError::InvalidOutput)
}

fn render_bytes(
    operation: i64,
    signed: &[i64],
    unsigned: &[u64],
    texts: &[&str],
    presence: u64,
) -> Result<Vec<u8>, MojoError> {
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
        launch_quota::LAUNCH_NO_READY | launch_quota::LAUNCH_BLOCKED => {
            text_bytes.checked_mul(2).ok_or(MojoError::InvalidInput)?
        }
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
    Ok(bytes.to_vec())
}

pub fn format_human_bytes(value: u64) -> Result<String, MojoError> {
    render(HUMAN_BYTES, &[], &[value], &[], 0)
}

pub fn format_human_count(value: u64) -> Result<String, MojoError> {
    render(HUMAN_COUNT, &[], &[value], &[], 0)
}

pub fn format_token_efficiency(input: u64, cached: u64, output: u64) -> Result<String, MojoError> {
    render(TOKEN_EFFICIENCY, &[], &[input, cached, output], &[], 0)
}

pub fn format_memory_percent(resident: u64, total: u64) -> Result<String, MojoError> {
    render(MEMORY_PERCENT, &[], &[resident, total], &[], 0)
}

pub fn format_text_sparkline(values: &[u64]) -> Result<String, MojoError> {
    render(TEXT_SPARKLINE, &[], values, &[], 0)
}

pub fn format_runtime_launch_scored_candidate(
    initial_profile_name: &str,
    candidate_name: &str,
    quota_summary: &str,
    selected_profile_status: Option<InfoRuntimeLaunchSelectedProfileStatus<'_>>,
) -> Result<InfoRuntimeLaunchScoredCandidateOutput, MojoError> {
    let (status, detail) = match selected_profile_status {
        None => (0_u64, ""),
        Some(InfoRuntimeLaunchSelectedProfileStatus::Ready) => (1, ""),
        Some(InfoRuntimeLaunchSelectedProfileStatus::Blocked { blocked_summary }) => {
            (2, blocked_summary)
        }
        Some(InfoRuntimeLaunchSelectedProfileStatus::ProbeFailed { error }) => (3, error),
    };
    let texts = [initial_profile_name, candidate_name, quota_summary, detail];
    let selection = render(RUNTIME_LAUNCH_SELECTION, &[], &[], &texts, status)?;
    let warning = render(RUNTIME_LAUNCH_WARNING, &[], &[], &texts, status)?;
    Ok(InfoRuntimeLaunchScoredCandidateOutput {
        warning: (!warning.is_empty()).then_some(warning),
        selection,
    })
}

pub fn format_runtime_provider_direct_launch_message(
    provider_id: &str,
    source: &str,
) -> Result<String, MojoError> {
    render(RUNTIME_PROVIDER_DIRECT, &[], &[], &[provider_id, source], 0)
}

pub fn format_runtime_launch_quota_inspect_hint(profile_name: &str) -> Result<String, MojoError> {
    render(RUNTIME_QUOTA_HINT, &[], &[], &[profile_name], 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_render_preserves_human_value_contracts() {
        assert_eq!(format_human_bytes(999).unwrap(), "999 B");
        assert_eq!(format_human_bytes(1536).unwrap(), "1.5 KiB");
        assert_eq!(format_human_count(999).unwrap(), "999");
        assert_eq!(format_human_count(1_500).unwrap(), "1.5K");
        assert_eq!(
            format_token_efficiency(200, 50, 100).unwrap(),
            "cache hit 25.0% · output share 33.3%"
        );
        assert_eq!(format_memory_percent(512, 1024).unwrap(), "50.0%");
        assert_eq!(format_text_sparkline(&[]).unwrap(), "-");
        assert_eq!(format_text_sparkline(&[0, 0]).unwrap(), "-");
        assert_eq!(
            format_text_sparkline(&[1, 2, 3]).unwrap().chars().count(),
            3
        );
    }
}
