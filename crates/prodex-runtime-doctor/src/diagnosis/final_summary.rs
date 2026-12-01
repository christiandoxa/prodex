use super::route_health::runtime_doctor_route_health;
use super::*;

mod compact;
mod continuations;
mod diagnosis;
mod log_summary;
mod planning;

pub(super) use continuations::runtime_doctor_has_context_dependent_fail_closed;
pub use log_summary::runtime_doctor_finalize_log_summary;

pub fn runtime_doctor_top_facet(summary: &RuntimeDoctorSummary, facet: &str) -> Option<String> {
    const MAX_VALUE_BYTES: usize = 4 * 1024 * 1024;
    let (value, count) = summary
        .facet_counts
        .get(facet)?
        .iter()
        .filter(|(value, _)| value.len() <= MAX_VALUE_BYTES)
        .max_by_key(|&(value, count)| (*count, value))?;
    Some(format!("{value} ({count})"))
}

pub fn runtime_doctor_finalize_summary(summary: &mut RuntimeDoctorSummary) {
    planning::update_pressure(summary);
    summary.route_health = runtime_doctor_route_health(summary);
    if summary.diagnosis.is_empty() {
        summary.diagnosis = diagnosis::runtime_doctor_default_diagnosis(summary);
    }
}

pub fn runtime_doctor_append_pointer_note(
    summary: &mut RuntimeDoctorSummary,
    pointer_note: Option<&str>,
) {
    if let Some(note) = pointer_note
        && !summary.diagnosis.contains(note)
    {
        summary.diagnosis = format!("{} {}", summary.diagnosis, note);
    }
}
