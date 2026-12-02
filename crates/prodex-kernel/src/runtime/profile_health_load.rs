//! Load and latency score policy for the proxy's bounded admission lanes.

use crate::KernelError;

pub fn profile_inflight_weight(heavy_context: bool) -> Result<usize, KernelError> {
    Ok(1 + usize::from(heavy_context))
}

pub fn profile_inflight_effective_hard_limit(
    configured_limit: usize,
    weight: usize,
) -> Result<usize, KernelError> {
    if weight == 0 {
        return Err(KernelError::InvalidInput);
    }
    Ok(configured_limit.max(weight))
}

pub fn profile_inflight_soft_limit(
    route_kind: i64,
    pressure_mode: bool,
    base_limit: usize,
) -> Result<usize, KernelError> {
    if !(0..=3).contains(&route_kind) {
        return Err(KernelError::InvalidInput);
    }
    if !pressure_mode {
        return Ok(base_limit.max(1));
    }
    let reduction = if matches!(route_kind, 0 | 2) { 1 } else { 2 };
    Ok(base_limit.saturating_sub(reduction).max(1))
}

pub fn profile_latency_penalty(
    elapsed_ms: u64,
    route_kind: i64,
    stage_kind: i64,
    max_penalty: u32,
) -> Result<u32, KernelError> {
    if !(0..=3).contains(&route_kind) || !(0..=2).contains(&stage_kind) {
        return Err(KernelError::InvalidInput);
    }
    let (good, warn, poor, severe) = match (route_kind, stage_kind) {
        (0, 1) | (2, 2) => (120, 300, 700, 1500),
        (1 | 3, _) => (80, 180, 400, 900),
        _ => (100, 250, 600, 1200),
    };
    Ok(match elapsed_ms {
        age if age <= good => 0,
        age if age <= warn => 2,
        age if age <= poor => 4,
        age if age <= severe => 7,
        _ => max_penalty,
    })
}

pub fn profile_latency_next_score(
    current_score: u32,
    observed_penalty: u32,
) -> Result<u32, KernelError> {
    if observed_penalty == 0 {
        return Ok(current_score.saturating_sub(2));
    }
    let weighted = (u64::from(current_score) * 2 + u64::from(observed_penalty)).div_ceil(3);
    u32::try_from(weighted).map_err(|_| KernelError::InvalidOutput)
}

pub fn profile_latency_failure_score(
    current_score: u32,
    failure_penalty: u32,
    max_penalty: u32,
) -> Result<u32, KernelError> {
    Ok(current_score
        .saturating_add(failure_penalty)
        .min(max_penalty))
}
