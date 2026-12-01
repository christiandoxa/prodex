use std::path::Path;

use super::*;

fn marker_field<'a>(
    summary: &'a RuntimeDoctorSummary,
    marker: &str,
    field: &str,
) -> Option<&'a str> {
    summary
        .marker_last_fields
        .get(marker)?
        .get(field)
        .map(String::as_str)
}

fn compact_list(values: &[String]) -> String {
    if values.is_empty() {
        "-".to_owned()
    } else {
        values[..values.len().min(5)].join("; ")
    }
}

pub fn runtime_doctor_fields_for_summary(
    summary: &RuntimeDoctorSummary,
    pointer_path: &Path,
) -> Vec<(String, String)> {
    let log_path = summary
        .log_path
        .as_ref()
        .map(|path| path.display().to_string());
    let binding = &summary.binding_state;
    let binding_state = prodex_mojo_core::rich::runtime_doctor_binding_display(
        prodex_mojo_core::rich::RuntimeDoctorBindingDisplayInput {
            active_profile: binding.active_profile.as_deref(),
            profile_count: binding.profile_count as u64,
            selected_profiles: binding.last_run_selected_profiles as u64,
            sources: [
                &binding.state,
                &binding.runtime_continuations,
                &binding.continuation_journal,
                &binding.merged_continuations,
            ]
            .map(
                |source| prodex_mojo_core::rich::RuntimeDoctorBindingDisplaySource {
                    response_bindings: source.response_bindings as u64,
                    session_bindings: source.session_bindings as u64,
                    turn_state_bindings: source.turn_state_bindings as u64,
                    session_id_bindings: source.session_id_bindings as u64,
                    total_bindings: source.total_bindings as u64,
                    profile_count: source.profile_count as u64,
                    missing_profile_bindings: source.missing_profile_bindings as u64,
                    top_profile: source
                        .profiles
                        .first()
                        .map(|profile| (profile.profile.as_str(), profile.total_bindings as u64)),
                },
            ),
        },
    )
    .expect("Mojo runtime-doctor binding display failed");
    let existence = |exists| if exists { "exists" } else { "missing" };
    let mut fields = vec![
        (
            "Log pointer".to_owned(),
            format!(
                "{} ({})",
                pointer_path.display(),
                existence(summary.pointer_exists)
            ),
        ),
        (
            "Latest log".to_owned(),
            format!(
                "{} ({})",
                log_path.as_deref().unwrap_or("-"),
                existence(summary.log_exists)
            ),
        ),
        (
            "Log sample".to_owned(),
            format!("{} lines", summary.line_count),
        ),
        ("Diagnosis".to_owned(), summary.diagnosis.clone()),
        (
            "Selection pressure".to_owned(),
            summary.selection_pressure.clone(),
        ),
        (
            "Transport pressure".to_owned(),
            summary.transport_pressure.clone(),
        ),
        (
            "Persistence pressure".to_owned(),
            summary.persistence_pressure.clone(),
        ),
        (
            "Quota freshness pressure".to_owned(),
            summary.quota_freshness_pressure.clone(),
        ),
        ("Profiles".to_owned(), summary.profiles.len().to_string()),
        ("Binding state".to_owned(), binding_state),
        (
            "Degraded routes".to_owned(),
            compact_list(&summary.degraded_routes),
        ),
        (
            "Suspect continuations".to_owned(),
            compact_list(&summary.suspect_continuation_bindings),
        ),
        (
            "Runtime brokers".to_owned(),
            compact_list(&summary.runtime_broker_identities),
        ),
    ];

    let legacy_previous =
        diagnosis::runtime_doctor_marker_count(summary, "previous_response_fresh_fallback");
    if legacy_previous > 0 {
        fields.push((
            "Legacy prev recovery".to_owned(),
            legacy_previous.to_string(),
        ));
    }
    let compact_final = diagnosis::runtime_doctor_marker_count(summary, "compact_final_failure");
    if compact_final > 0 {
        fields.push(("Compact final".to_owned(), compact_final.to_string()));
        fields.extend(
            [
                ("Compact exit", "exit"),
                ("Compact reason", "reason"),
                ("Compact last fail", "last_failure"),
            ]
            .map(|(label, key)| {
                let value = marker_field(summary, "compact_final_failure", key).unwrap_or("-");
                (label.to_owned(), value.to_owned())
            }),
        );
    }
    if diagnosis::runtime_doctor_marker_count(summary, "selection_skip_sync_probe") > 0 {
        let deferred = marker_field(summary, "selection_skip_sync_probe", "cold_start_jobs")
            .map(|jobs| format!("{jobs} job(s)"))
            .or_else(|| {
                marker_field(summary, "selection_skip_sync_probe", "cold_start_profiles")
                    .map(|profiles| format!("{profiles} profile(s)"))
            })
            .unwrap_or_else(|| "-".to_owned());
        fields.push(("Sync-probe deferred".to_owned(), deferred));
    }
    if diagnosis::runtime_doctor_marker_count(summary, "profile_probe_refresh_backpressure") > 0 {
        let profile =
            marker_field(summary, "profile_probe_refresh_backpressure", "profile").unwrap_or("-");
        fields.push(("Probe pressure profile".to_owned(), profile.to_owned()));
    }
    if let Some(reason) = diagnosis::runtime_doctor_top_facet(summary, "reason") {
        fields.push(("Hot reason".to_owned(), reason));
    }
    fields
}

pub fn runtime_doctor_json_value(summary: &RuntimeDoctorSummary) -> serde_json::Value {
    serde_json::to_value(summary).expect("runtime doctor serialization should always succeed")
}

pub fn runtime_doctor_json_value_with_policy_suggestions(
    summary: &RuntimeDoctorSummary,
    snapshot: RuntimeDoctorTuningSnapshot,
) -> serde_json::Value {
    let mut value = runtime_doctor_json_value(summary);
    if let Some(object) = value.as_object_mut() {
        let suggestions = suggestions::runtime_doctor_policy_suggestions(summary, snapshot);
        object.insert(
            "policy_suggestion_count".to_string(),
            serde_json::Value::from(suggestions.len()),
        );
        object.insert(
            "policy_suggestions".to_string(),
            serde_json::to_value(suggestions)
                .unwrap_or_else(|_| serde_json::Value::Array(Vec::new())),
        );
    }
    value
}
