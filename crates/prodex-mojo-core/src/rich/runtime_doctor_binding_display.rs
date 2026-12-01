//! Runtime-doctor binding text from aggregated source facts.
use crate::MojoError;
use std::fmt::Write;

/// One source whose profile order comes from binding aggregation.
#[derive(Clone, Copy, Default)]
pub struct RuntimeDoctorBindingDisplaySource<'a> {
    pub response_bindings: u64,
    pub session_bindings: u64,
    pub turn_state_bindings: u64,
    pub session_id_bindings: u64,
    pub total_bindings: u64,
    pub profile_count: u64,
    pub missing_profile_bindings: u64,
    pub top_profile: Option<(&'a str, u64)>,
}

/// Ordered state, runtime, journal and merged binding-source facts.
pub struct RuntimeDoctorBindingDisplayInput<'a> {
    pub active_profile: Option<&'a str>,
    pub profile_count: u64,
    pub selected_profiles: u64,
    pub sources: [RuntimeDoctorBindingDisplaySource<'a>; 4],
}

/// Format binding counts, source labels and absent-name placeholders.
pub fn runtime_doctor_binding_display(
    input: RuntimeDoctorBindingDisplayInput<'_>,
) -> Result<String, MojoError> {
    let capacity = input
        .sources
        .iter()
        .filter_map(|source| source.top_profile.map(|(name, _)| name))
        .chain(input.active_profile)
        .try_fold(2048_usize, |total, value| total.checked_add(value.len()))
        .ok_or(MojoError::InvalidInput)?;
    let capacity = i64::try_from(capacity).map_err(|_| MojoError::InvalidInput)?;
    let mut text = String::with_capacity(capacity as usize);
    write!(
        text,
        "active={} profiles={} selected={}",
        input.active_profile.unwrap_or("-"),
        input.profile_count,
        input.selected_profiles
    )
    .map_err(|_| MojoError::InvalidOutput)?;

    let mut missing = 0_u64;
    for (label, source) in ["state", "runtime", "journal", "merged"]
        .into_iter()
        .zip(input.sources)
    {
        write!(
            text,
            " | {label} r={} s={} t={} sid={} total={} profiles={} top=",
            source.response_bindings,
            source.session_bindings,
            source.turn_state_bindings,
            source.session_id_bindings,
            source.total_bindings,
            source.profile_count
        )
        .map_err(|_| MojoError::InvalidOutput)?;
        if let Some((name, count)) = source.top_profile {
            write!(text, "{name}={count}").map_err(|_| MojoError::InvalidOutput)?;
        } else {
            text.push('-');
        }
        missing = missing.wrapping_add(source.missing_profile_bindings);
    }
    write!(text, " | missing={missing}").map_err(|_| MojoError::InvalidOutput)?;
    Ok(text)
}

#[cfg(test)]
#[path = "runtime_doctor_binding_display_tests.rs"]
mod tests;
