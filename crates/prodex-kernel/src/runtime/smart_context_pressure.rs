use super::SmartContextPressureSnapshot;

pub fn smart_context_pressure_snapshot(
    model_context_window_tokens: Option<u64>,
    reserved_output_tokens: u64,
    effective_input_tokens: u64,
    effective_input_source: i64,
    unknown_token_window: bool,
    zero_context_window: bool,
    reserved_output_consumes_window: bool,
) -> Result<SmartContextPressureSnapshot, crate::KernelError> {
    if !(0..=3).contains(&effective_input_source) {
        return Err(crate::KernelError::InvalidInput);
    }
    let usable =
        model_context_window_tokens.and_then(|window| window.checked_sub(reserved_output_tokens));
    let pressure = usable
        .and_then(|window| {
            effective_input_tokens
                .saturating_mul(10_000)
                .checked_div(window)
        })
        .map(|pressure| u32::try_from(pressure).unwrap_or(u32::MAX));
    Ok(SmartContextPressureSnapshot {
        effective_usable_context_tokens: usable,
        effective_used_tokens: effective_input_tokens,
        pressure_basis_points: pressure,
        pressure_band: match pressure {
            None => 0,
            Some(0..5_000) => 1,
            Some(5_000..7_500) => 2,
            Some(7_500..9_000) => 3,
            Some(9_000..10_000) => 4,
            Some(_) => 5,
        },
        absolute_safety_floor_tokens: if model_context_window_tokens.is_some() {
            (usable.unwrap_or_default() / 20).clamp(1_000, 8_000)
        } else {
            2_000
        },
        estimator_confidence: if unknown_token_window
            || zero_context_window
            || reserved_output_consumes_window
        {
            2
        } else {
            match effective_input_source {
                0 | 2 => 0,
                1 => 1,
                _ => 2,
            }
        },
    })
}
