/// Facts used by Smart Context to decide request admission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextBodyAdmissionInput {
    pub body_bytes: u64,
    pub websocket: bool,
    pub route_supported: bool,
    pub content_type_supported: bool,
    pub marker_present: bool,
    pub static_context_required: bool,
    pub websocket_generate_false: bool,
}

/// Caller-owned facts used after Serde has acquired a JSON value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextBodyShapeInput {
    pub json_valid: bool,
    pub json_shape_valid: bool,
    pub json_shape_reason: u8,
    pub rewrite_candidate: bool,
    pub static_context_changed: bool,
}

pub fn smart_context_body_admission_reason(
    input: SmartContextBodyAdmissionInput,
) -> Result<Option<&'static str>, crate::KernelError> {
    Ok(if !input.route_supported {
        Some("unsupported_route")
    } else if !input.content_type_supported {
        Some("unsupported_content_type")
    } else if input.body_bytes < 512 && !input.marker_present && !input.static_context_required {
        Some("below_minimum_body")
    } else if input.websocket && input.websocket_generate_false {
        Some("websocket_generate_false")
    } else if input.websocket && input.body_bytes > 96 * 1024 && !input.marker_present {
        Some("websocket_large_payload")
    } else if !input.websocket && input.body_bytes > 256 * 1024 && !input.marker_present {
        Some("body_too_large")
    } else {
        None
    })
}

pub fn smart_context_body_shape_reason(
    input: SmartContextBodyShapeInput,
) -> Result<Option<&'static str>, crate::KernelError> {
    if input.json_shape_reason > 2 {
        return Err(crate::KernelError::InvalidInput);
    }
    Ok(if !input.json_valid {
        Some("invalid_json")
    } else if !input.json_shape_valid {
        Some(if input.json_shape_reason == 1 {
            "json_depth_limit"
        } else {
            "json_node_limit"
        })
    } else if !input.rewrite_candidate && !input.static_context_changed {
        Some("no_duplicate_candidate")
    } else {
        None
    })
}

pub fn smart_context_rewrite_outcome(
    body_bytes_before: usize,
    body_bytes_after: usize,
    rehydrated_refs: usize,
    tool_outputs_condensed: usize,
    duplicate_texts: usize,
    static_context_deltas: usize,
) -> Result<&'static str, crate::KernelError> {
    use std::cmp::Ordering;
    Ok(
        if rehydrated_refs > 0
            && tool_outputs_condensed == 0
            && duplicate_texts == 0
            && static_context_deltas == 0
        {
            "ok_rehydrate_exact"
        } else {
            match body_bytes_after.cmp(&body_bytes_before) {
                Ordering::Less => "ok_saved",
                Ordering::Equal => "zero_savings",
                Ordering::Greater => "growth",
            }
        },
    )
}

/// Renders the stable labels persisted in rewrite telemetry and diagnostic logs.
pub fn smart_context_telemetry_label(kind: i64, value: u64) -> Result<String, crate::KernelError> {
    let labels: &[&str] = match kind {
        0 => &[
            "unknown",
            "low",
            "moderate",
            "high",
            "critical",
            "exhausted",
        ],
        1 => &["high", "medium", "low"],
        2 => &["apply", "shadow", "disabled"],
        3 => &[
            "exact_pass_through",
            "large_lossless",
            "artifact_condensed",
            "minimal_refs_only",
        ],
        4 => &[
            "tool_output",
            "tool_argument",
            "duplicate_context",
            "repeat_tool_output",
            "blob_output",
            "rehydration",
            "static_context",
            "repo_state",
        ],
        5 => &[
            "exact_mode",
            "previous_response",
            "turn_state",
            "session",
            "tool_output_without_artifact",
        ],
        6 => &[
            "exactness_required",
            "static_context_changed",
            "missing_rehydrate_refs",
            "unknown_token_window",
            "unsafe_accounting",
            "recent_rewrite_savings_safe",
            "plenty_of_budget",
            "moderate_budget",
            "tight_budget",
            "critical_budget",
        ],
        7 => &["ok_rehydrate_exact", "ok_saved", "zero_savings", "growth"],
        _ => return Err(crate::KernelError::InvalidInput),
    };
    if matches!(kind, 4..=6) {
        let selected: Vec<_> = labels
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(bit, label)| (value & (1 << bit) != 0).then_some(label))
            .collect();
        return Ok(if selected.is_empty() {
            "-".to_owned()
        } else {
            selected.join(",")
        });
    }
    usize::try_from(value)
        .ok()
        .and_then(|index| labels.get(index))
        .map(|label| (*label).to_owned())
        .ok_or(crate::KernelError::InvalidInput)
}

#[cfg(test)]
mod request_plan_tests {
    use super::*;

    #[test]
    fn body_admission_plan_preserves_safety_precedence_and_limits() {
        let base = SmartContextBodyAdmissionInput {
            body_bytes: 2_048,
            websocket: false,
            route_supported: true,
            content_type_supported: true,
            marker_present: false,
            static_context_required: false,
            websocket_generate_false: false,
        };
        assert_eq!(smart_context_body_admission_reason(base).unwrap(), None);
        assert_eq!(
            smart_context_body_admission_reason(SmartContextBodyAdmissionInput {
                route_supported: false,
                ..base
            })
            .unwrap(),
            Some("unsupported_route")
        );
        assert_eq!(
            smart_context_body_admission_reason(SmartContextBodyAdmissionInput {
                body_bytes: 1,
                ..base
            })
            .unwrap(),
            Some("below_minimum_body")
        );
        assert_eq!(
            smart_context_body_admission_reason(SmartContextBodyAdmissionInput {
                websocket: true,
                websocket_generate_false: true,
                ..base
            })
            .unwrap(),
            Some("websocket_generate_false")
        );
        assert_eq!(
            smart_context_body_admission_reason(SmartContextBodyAdmissionInput {
                body_bytes: 256 * 1024 + 1,
                ..base
            })
            .unwrap(),
            Some("body_too_large")
        );
    }

    #[test]
    fn body_shape_plan_covers_malformed_json_limits_and_noop() {
        assert_eq!(
            smart_context_body_shape_reason(SmartContextBodyShapeInput {
                json_valid: false,
                json_shape_valid: true,
                json_shape_reason: 0,
                rewrite_candidate: false,
                static_context_changed: false,
            })
            .unwrap(),
            Some("invalid_json")
        );
        assert_eq!(
            smart_context_body_shape_reason(SmartContextBodyShapeInput {
                json_valid: true,
                json_shape_valid: false,
                json_shape_reason: 1,
                rewrite_candidate: false,
                static_context_changed: false,
            })
            .unwrap(),
            Some("json_depth_limit")
        );
        assert_eq!(
            smart_context_body_shape_reason(SmartContextBodyShapeInput {
                json_valid: true,
                json_shape_valid: true,
                json_shape_reason: 0,
                rewrite_candidate: false,
                static_context_changed: false,
            })
            .unwrap(),
            Some("no_duplicate_candidate")
        );
    }

    #[test]
    fn rewrite_outcome_and_telemetry_labels_are_kernel_owned() {
        assert_eq!(
            smart_context_rewrite_outcome(100, 101, 1, 0, 0, 0).unwrap(),
            "ok_rehydrate_exact"
        );
        assert_eq!(
            smart_context_rewrite_outcome(100, 80, 0, 0, 0, 0).unwrap(),
            "ok_saved"
        );
        assert_eq!(
            smart_context_telemetry_label(4, 1 | (1 << 5)).unwrap(),
            "tool_output,rehydration"
        );
        assert_eq!(smart_context_telemetry_label(5, 0).unwrap(), "-");
    }
}
