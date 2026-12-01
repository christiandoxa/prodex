use std::collections::{BTreeMap, BTreeSet};

use crate::{
    RuntimeDoctorBindingProfileSummary, RuntimeDoctorBindingSourceSummary,
    RuntimeDoctorBindingStateSummary,
};

#[derive(Debug, Clone, Copy)]
pub struct RuntimeDoctorBindingSourceInput<'a, B> {
    pub response_profile_bindings: &'a BTreeMap<String, B>,
    pub session_profile_bindings: &'a BTreeMap<String, B>,
    pub turn_state_bindings: &'a BTreeMap<String, B>,
    pub session_id_bindings: &'a BTreeMap<String, B>,
}

#[derive(Debug, Clone, Copy)]
pub struct RuntimeDoctorBindingStateInput<'a, B> {
    pub active_profile: Option<&'a str>,
    pub profile_names: &'a [String],
    pub last_run_selected_profiles: usize,
    pub state: RuntimeDoctorBindingSourceInput<'a, B>,
    pub runtime_continuations: RuntimeDoctorBindingSourceInput<'a, B>,
    pub continuation_journal: RuntimeDoctorBindingSourceInput<'a, B>,
    pub merged_continuations: RuntimeDoctorBindingSourceInput<'a, B>,
}

const MAX_BINDING_ROWS: usize = 1_000_000;
const MISSING_SAMPLE_LIMIT: usize = 8;

fn runtime_doctor_binding_source_summary<B, F, G>(
    input: RuntimeDoctorBindingSourceInput<'_, B>,
    known_profiles: &BTreeSet<&str>,
    profile_name: F,
    bound_at: G,
) -> RuntimeDoctorBindingSourceSummary
where
    F: Fn(&B) -> &str + Copy,
    G: Fn(&B) -> i64 + Copy,
{
    // Sample missing profiles by binding kind, then by the map's key order.
    let kinds = [
        ("response", input.response_profile_bindings),
        ("session", input.session_profile_bindings),
        ("turn_state", input.turn_state_bindings),
        ("session_id", input.session_id_bindings),
    ];
    let counts = kinds.map(|(_, bindings)| bindings.len());
    let [
        response_bindings,
        session_bindings,
        turn_state_bindings,
        session_id_bindings,
    ] = counts;
    let total_bindings = counts.into_iter().sum();
    assert!(
        total_bindings <= MAX_BINDING_ROWS,
        "too many runtime-doctor binding rows"
    );

    let mut summary = RuntimeDoctorBindingSourceSummary {
        response_bindings,
        session_bindings,
        turn_state_bindings,
        session_id_bindings,
        total_bindings,
        ..Default::default()
    };
    let mut by_profile = BTreeMap::<&str, [usize; 4]>::new();
    for (kind, (label, bindings)) in kinds.into_iter().enumerate() {
        for (key, binding) in bindings {
            let profile = profile_name(binding);
            by_profile.entry(profile).or_default()[kind] += 1;
            let timestamp = bound_at(binding);
            summary.oldest_bound_at = Some(
                summary
                    .oldest_bound_at
                    .map_or(timestamp, |oldest| oldest.min(timestamp)),
            );
            summary.newest_bound_at = Some(
                summary
                    .newest_bound_at
                    .map_or(timestamp, |newest| newest.max(timestamp)),
            );
            if !known_profiles.contains(profile) {
                summary.missing_profile_bindings += 1;
                if summary.missing_profile_binding_samples.len() < MISSING_SAMPLE_LIMIT {
                    summary
                        .missing_profile_binding_samples
                        .push(format!("{label}:{key}->{profile}"));
                }
            }
        }
    }
    summary.profile_count = by_profile.len();
    summary.profiles = by_profile
        .into_iter()
        .map(|(profile, [response, session, turn_state, session_id])| {
            RuntimeDoctorBindingProfileSummary {
                profile: profile.to_owned(),
                response_bindings: response,
                session_bindings: session,
                turn_state_bindings: turn_state,
                session_id_bindings: session_id,
                total_bindings: response + session + turn_state + session_id,
            }
        })
        .collect();
    summary.profiles.sort_unstable_by(|left, right| {
        right
            .total_bindings
            .cmp(&left.total_bindings)
            .then_with(|| left.profile.cmp(&right.profile))
    });
    summary
}

pub fn runtime_doctor_binding_state_summary<B, F, G>(
    input: RuntimeDoctorBindingStateInput<'_, B>,
    profile_name: F,
    bound_at: G,
) -> RuntimeDoctorBindingStateSummary
where
    F: Fn(&B) -> &str + Copy,
    G: Fn(&B) -> i64 + Copy,
{
    let known_profiles = input
        .profile_names
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    RuntimeDoctorBindingStateSummary {
        active_profile: input.active_profile.map(str::to_string),
        profile_count: input.profile_names.len(),
        last_run_selected_profiles: input.last_run_selected_profiles,
        state: runtime_doctor_binding_source_summary(
            input.state,
            &known_profiles,
            profile_name,
            bound_at,
        ),
        runtime_continuations: runtime_doctor_binding_source_summary(
            input.runtime_continuations,
            &known_profiles,
            profile_name,
            bound_at,
        ),
        continuation_journal: runtime_doctor_binding_source_summary(
            input.continuation_journal,
            &known_profiles,
            profile_name,
            bound_at,
        ),
        merged_continuations: runtime_doctor_binding_source_summary(
            input.merged_continuations,
            &known_profiles,
            profile_name,
            bound_at,
        ),
    }
}
