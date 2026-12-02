use super::*;

pub(super) const SMART_CONTEXT_MODEL_SCAN_MAX_BYTES: usize = 4 * 1024;
const SMART_CONTEXT_MODEL_NAME_MAX_BYTES: usize = 128;

pub fn smart_context_model_name_from_body(body: &[u8]) -> Option<String> {
    if body.is_empty() {
        return None;
    }
    if body.len() <= SMART_CONTEXT_MODEL_SCAN_MAX_BYTES
        && let Ok(value) = serde_json::from_slice::<serde_json::Value>(body)
    {
        return smart_context_model_name_from_value(&value);
    }
    let scan_len = body.len().min(SMART_CONTEXT_MODEL_SCAN_MAX_BYTES);
    let scan = std::str::from_utf8(&body[..scan_len]).ok()?;
    smart_context_model_name_from_json_prefix(scan).or_else(|| {
        serde_json::from_slice::<serde_json::Value>(body)
            .ok()
            .and_then(|value| smart_context_model_name_from_value(&value))
    })
}

pub fn smart_context_normalized_model_name(value: Option<&str>) -> Option<String> {
    value.and_then(normalized_model_name).map(str::to_owned)
}

pub(super) fn normalized_model_name(value: &str) -> Option<&str> {
    if value.len() > SMART_CONTEXT_MODEL_SCAN_MAX_BYTES {
        return None;
    }
    let value = value.trim();
    (!value.is_empty()
        && value.len() <= SMART_CONTEXT_MODEL_NAME_MAX_BYTES
        && !value.chars().any(char::is_control))
    .then_some(value)
}

pub(super) fn smart_context_model_name_from_value(value: &serde_json::Value) -> Option<String> {
    smart_context_normalized_model_name(value.get("model")?.as_str())
}

pub(super) fn smart_context_model_name_from_json_prefix(text: &str) -> Option<String> {
    let (_, after_key) = text.split_once("\"model\"")?;
    let after_colon = after_key.trim_start().strip_prefix(':')?.trim_start();
    let mut chars = after_colon.strip_prefix('"')?.chars();
    let mut model = String::new();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => model.push(chars.next()?),
            '"' => {
                let normalized = normalized_model_name(&model)?;
                return if normalized.len() == model.len() {
                    Some(model)
                } else {
                    Some(normalized.to_owned())
                };
            }
            ch if ch.is_control() => return None,
            ch => model.push(ch),
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartContextExactnessDecision {
    Allow,
    RequireExact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SmartContextExactnessReason {
    ExplicitExactMode,
    PreviousResponseAffinity,
    TurnStateAffinity,
    SessionAffinity,
    ToolOutputWithoutArtifact,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SmartContextExactnessInput {
    pub exact_mode: bool,
    pub previous_response_id: Option<String>,
    pub turn_state: Option<String>,
    pub session_id: Option<String>,
    pub tool_output_without_artifact: bool,
    pub missing_rehydrate_refs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartContextExactnessGuard {
    pub decision: SmartContextExactnessDecision,
    pub reasons: Vec<SmartContextExactnessReason>,
}

pub fn smart_context_exactness_guard(
    input: SmartContextExactnessInput,
) -> SmartContextExactnessGuard {
    let decision = prodex_kernel::runtime::smart_context_exactness_plan(
        input.exact_mode,
        input.previous_response_id.as_deref().is_some_and(non_empty),
        input.turn_state.as_deref().is_some_and(non_empty),
        input.session_id.as_deref().is_some_and(non_empty),
        input.tool_output_without_artifact,
    )
    .expect("kernel Smart Context exactness planner returned invalid output");
    SmartContextExactnessGuard {
        decision: match decision.0 {
            0 => SmartContextExactnessDecision::Allow,
            1 => SmartContextExactnessDecision::RequireExact,
            _ => unreachable!("kernel Smart Context exactness decision was validated"),
        },
        reasons: smart_context_exactness_reasons_from_bits(decision.1),
    }
}

fn smart_context_exactness_reasons_from_bits(bits: u64) -> Vec<SmartContextExactnessReason> {
    [
        (1_u64 << 0, SmartContextExactnessReason::ExplicitExactMode),
        (
            1_u64 << 1,
            SmartContextExactnessReason::PreviousResponseAffinity,
        ),
        (1_u64 << 2, SmartContextExactnessReason::TurnStateAffinity),
        (1_u64 << 3, SmartContextExactnessReason::SessionAffinity),
        (
            1_u64 << 4,
            SmartContextExactnessReason::ToolOutputWithoutArtifact,
        ),
    ]
    .into_iter()
    .filter_map(|(bit, reason)| (bits & bit != 0).then_some(reason))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_prefix_scan_preserves_compatibility_with_truncated_bodies() {
        for (text, expected) in [
            (
                "{\"model\"\u{2003}:\u{3000}\"gpt-5.5-mini\"",
                Some("gpt-5.5-mini"),
            ),
            (r#"{"model":"gpt\"5""#, Some("gpt\"5")),
            (r#"{"message":"model","model":"ignored""#, None),
            ("{\"model\":\"bad\u{0007}model\"", None),
            (r#"{"model":"unterminated"#, None),
        ] {
            assert_eq!(
                smart_context_model_name_from_body(text.as_bytes()).as_deref(),
                expected
            );
        }
        let padded = format!(r#"{{"model":"{}gpt-5.4""#, " ".repeat(200));
        assert_eq!(
            smart_context_model_name_from_body(padded.as_bytes()).as_deref(),
            Some("gpt-5.4")
        );
    }

    #[test]
    fn exactness_planner_preserves_expected_reasons_in_every_feature_mode() {
        use SmartContextExactnessDecision::{Allow, RequireExact};
        use SmartContextExactnessReason::{
            ExplicitExactMode, PreviousResponseAffinity, SessionAffinity,
            ToolOutputWithoutArtifact, TurnStateAffinity,
        };

        let cases = [
            (SmartContextExactnessInput::default(), Allow, vec![]),
            (
                SmartContextExactnessInput {
                    exact_mode: true,
                    ..Default::default()
                },
                RequireExact,
                vec![ExplicitExactMode],
            ),
            (
                SmartContextExactnessInput {
                    previous_response_id: Some("response".into()),
                    ..Default::default()
                },
                RequireExact,
                vec![PreviousResponseAffinity],
            ),
            (
                SmartContextExactnessInput {
                    turn_state: Some("turn".into()),
                    ..Default::default()
                },
                RequireExact,
                vec![TurnStateAffinity],
            ),
            (
                SmartContextExactnessInput {
                    session_id: Some("session".into()),
                    ..Default::default()
                },
                RequireExact,
                vec![SessionAffinity],
            ),
            (
                SmartContextExactnessInput {
                    tool_output_without_artifact: true,
                    ..Default::default()
                },
                RequireExact,
                vec![ToolOutputWithoutArtifact],
            ),
            (
                SmartContextExactnessInput {
                    exact_mode: true,
                    previous_response_id: Some("response".into()),
                    turn_state: Some("turn".into()),
                    session_id: Some("session".into()),
                    tool_output_without_artifact: true,
                    ..Default::default()
                },
                RequireExact,
                vec![
                    ExplicitExactMode,
                    PreviousResponseAffinity,
                    TurnStateAffinity,
                    SessionAffinity,
                    ToolOutputWithoutArtifact,
                ],
            ),
            (
                SmartContextExactnessInput {
                    previous_response_id: Some(" \t ".into()),
                    turn_state: Some("".into()),
                    session_id: Some("  ".into()),
                    missing_rehydrate_refs: vec!["ignored".into()],
                    ..Default::default()
                },
                Allow,
                vec![],
            ),
        ];

        for (input, decision, reasons) in cases {
            assert_eq!(
                smart_context_exactness_guard(input),
                SmartContextExactnessGuard { decision, reasons }
            );
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartContextArtifactRef {
    pub id: String,
    pub byte_len: usize,
    pub content_hash: String,
}
