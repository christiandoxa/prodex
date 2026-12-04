use super::*;
use prodex_kernel::runtime_decisions::{
    SmartContextDuplicateTextCandidate, SmartContextDuplicateTextMode,
    smart_context_duplicate_text_plan,
};
use serde_json::Value;

const INLINE_REFERENCE_PREFIX: &str = "[prodex-context-ref v=1 source=original-input[";

enum ToolOutputText {
    Output,
    Part(usize),
}

fn tool_output_texts(output: &Value) -> impl Iterator<Item = (ToolOutputText, &str)> {
    let whole = output.as_str().map(|text| (ToolOutputText::Output, text));
    let parts = output
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, part)| {
            if part.get("type").and_then(Value::as_str) != Some("input_text") {
                return None;
            }
            let text = part.get("text")?.as_str()?;
            Some((ToolOutputText::Part(index), text))
        });
    whole.into_iter().chain(parts)
}

fn duplicate_text_candidates(
    value: &Value,
    mode: SmartContextDuplicateTextMode,
) -> (
    Vec<SmartContextDuplicateTextCandidate<'_>>,
    Vec<ToolOutputText>,
) {
    crate::json_boundary::validate_app_json_value(value)
        .expect("Smart Context input JSON exceeds its bounds");
    let mut candidates = Vec::new();
    let mut locations = Vec::new();
    let Some(input) = value.get("input").and_then(Value::as_array) else {
        return (candidates, locations);
    };
    for (input_index, item) in input.iter().enumerate() {
        if !matches!(
            item.get("type").and_then(Value::as_str),
            Some("function_call_output" | "custom_tool_call_output")
        ) {
            continue;
        }
        let Some(output) = item.get("output") else {
            continue;
        };
        let role = item.get("role").and_then(Value::as_str).unwrap_or_default();
        for (location, text) in tool_output_texts(output) {
            let digest = if mode == SmartContextDuplicateTextMode::Rewrite
                && text.len() >= SMART_CONTEXT_DUPLICATE_TEXT_MIN_BYTES
            {
                runtime_proxy_crate::smart_context_hash_text(text)
            } else {
                String::new()
            };
            candidates.push(SmartContextDuplicateTextCandidate {
                digest,
                text,
                role,
                input_index,
            });
            if mode == SmartContextDuplicateTextMode::Rewrite {
                locations.push(location);
            }
        }
    }
    (candidates, locations)
}

pub(super) fn runtime_smart_context_dedupe_input_text_within_request(
    value: &mut Value,
    stats: &mut RuntimeSmartContextTransformStats,
) {
    let mode = SmartContextDuplicateTextMode::Rewrite;
    let (candidates, locations) = duplicate_text_candidates(value, mode);
    let plan = smart_context_duplicate_text_plan(&candidates, mode)
        .expect("Smart Context duplicate rewrite plan failed");
    let replacements = candidates
        .into_iter()
        .zip(locations)
        .zip(plan.replacement_sources)
        .filter_map(|((candidate, location), source)| {
            let source = source?;
            let digest = &candidate.digest;
            let bytes = candidate.text.len();
            let marker =
                format!("{INLINE_REFERENCE_PREFIX}{source}] digest={digest} bytes={bytes}]");
            Some((candidate.input_index, location, marker))
        })
        .collect::<Vec<_>>();
    let replacement_count = replacements.len();
    for (input_index, location, marker) in replacements {
        let output = &mut value["input"][input_index]["output"];
        let target = match location {
            ToolOutputText::Output => output,
            ToolOutputText::Part(index) => &mut output[index]["text"],
        };
        *target = Value::String(marker);
    }
    stats.duplicate_texts += replacement_count;
}

pub(super) fn runtime_smart_context_has_duplicate_input_text(value: &Value) -> bool {
    let mode = SmartContextDuplicateTextMode::Probe;
    let (candidates, _) = duplicate_text_candidates(value, mode);
    let plan = smart_context_duplicate_text_plan(&candidates, mode)
        .expect("Smart Context duplicate probe failed");
    plan.candidate_limit_exceeded || plan.replacement_sources.iter().any(Option::is_some)
}

pub(super) const SMART_CONTEXT_INLINE_REFERENCE_PROTOCOL: &str = "Prodex context reference protocol v1: a `prodex-context-ref` value is byte-for-byte identical to the referenced `original-input[N]` value in this request. Resolve it only from that earlier input item and verify its SHA-256 `sc2:` digest and byte length. No external retrieval is available.";

pub(super) fn runtime_smart_context_append_inline_reference_protocol(
    value: &mut serde_json::Value,
    stats: &RuntimeSmartContextTransformStats,
) -> bool {
    if stats.duplicate_texts == 0 {
        return false;
    }
    let Some(input) = value
        .get_mut("input")
        .and_then(serde_json::Value::as_array_mut)
    else {
        return false;
    };
    input.push(serde_json::json!({
        "type": "message",
        "role": "developer",
        "content": SMART_CONTEXT_INLINE_REFERENCE_PROTOCOL,
    }));
    true
}

pub(super) fn runtime_smart_context_expand_inline_references(
    original: &Value,
    candidate: &Value,
) -> Option<Value> {
    crate::json_boundary::validate_app_json_value(original)
        .expect("Smart Context source JSON exceeds its bounds");
    crate::json_boundary::validate_app_json_value(candidate)
        .expect("Smart Context candidate JSON exceeds its bounds");
    let inputs = original.get("input")?.as_array()?;
    let sources = inputs
        .iter()
        .map(|value| {
            let mut texts = Vec::new();
            collect_inline_sources(value, &mut texts);
            texts
        })
        .collect::<Vec<_>>();
    let mut expanded = candidate.clone();
    expand_inline_references(&mut expanded, &sources)?;
    Some(expanded)
}

struct InlineSource<'a> {
    text: &'a str,
    digest: String,
}

fn collect_inline_sources<'a>(value: &'a Value, texts: &mut Vec<InlineSource<'a>>) {
    match value {
        Value::String(text) => texts.push(InlineSource {
            text,
            digest: runtime_proxy_crate::smart_context_hash_text(text),
        }),
        Value::Array(items) => items
            .iter()
            .for_each(|item| collect_inline_sources(item, texts)),
        Value::Object(fields) => fields
            .values()
            .for_each(|item| collect_inline_sources(item, texts)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn expand_inline_references(value: &mut Value, sources: &[Vec<InlineSource<'_>>]) -> Option<()> {
    match value {
        Value::String(text) if text.starts_with("[prodex-context-ref ") => {
            let reference = InlineReference::parse(text)?;
            let legacy = reference.digest.starts_with("sc:");
            let source = sources.get(reference.input_index)?.iter().find(|source| {
                source.text.len() == reference.bytes
                    && if legacy {
                        runtime_proxy_crate::smart_context_hash_matches_text(
                            reference.digest,
                            source.text,
                        )
                    } else {
                        source.digest == reference.digest
                    }
            })?;
            text.clear();
            text.try_reserve_exact(source.text.len())
                .expect("inline reference output exceeds capacity");
            text.push_str(source.text);
            Some(())
        }
        Value::Array(items) => items
            .iter_mut()
            .try_for_each(|item| expand_inline_references(item, sources)),
        Value::Object(fields) => fields
            .values_mut()
            .try_for_each(|item| expand_inline_references(item, sources)),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => Some(()),
    }
}

struct InlineReference<'a> {
    input_index: usize,
    digest: &'a str,
    bytes: usize,
}

impl<'a> InlineReference<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let body = text
            .strip_prefix(INLINE_REFERENCE_PREFIX)?
            .strip_suffix(']')?;
        let (input_index, body) = body.split_once("] digest=")?;
        let (digest, bytes) = body.split_once(" bytes=")?;
        let (digits, width) = if let Some(hex) = digest.strip_prefix("sc2:") {
            (hex, 64)
        } else {
            (digest.strip_prefix("sc:")?, 16)
        };
        if digits.len() != width
            || !digits
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return None;
        }
        Some(Self {
            input_index: input_index.parse().ok()?,
            digest,
            bytes: bytes.parse().ok()?,
        })
    }
}

pub(super) fn runtime_smart_context_inline_reference_round_trip_is_exact(
    original: &serde_json::Value,
    expanded: &mut serde_json::Value,
) -> bool {
    let Some(input) = expanded
        .get_mut("input")
        .and_then(serde_json::Value::as_array_mut)
    else {
        return false;
    };
    let protocol = serde_json::json!({
        "type": "message",
        "role": "developer",
        "content": SMART_CONTEXT_INLINE_REFERENCE_PROTOCOL,
    });
    if input.last() != Some(&protocol) {
        return false;
    }
    input.pop();
    expanded == original
}

pub(super) fn runtime_smart_context_critical_signal_self_check(
    before: &[u8],
    after: &[u8],
) -> prodex_context::CriticalSignalSelfCheck {
    let before = String::from_utf8_lossy(before);
    let after = String::from_utf8_lossy(after);
    prodex_context::critical_signal_self_check(&before, &after)
}

pub(super) fn runtime_smart_context_regression_self_check(
    before: &[u8],
    after: &[u8],
    before_count: &runtime_proxy_crate::SmartContextTokenCount,
    after_count: &runtime_proxy_crate::SmartContextTokenCount,
    critical_signal_check: prodex_context::CriticalSignalSelfCheck,
    exactness_guard: runtime_proxy_crate::SmartContextExactnessGuard,
    missing_rehydrate_refs: Vec<String>,
) -> runtime_proxy_crate::SmartContextRegressionSelfCheck {
    let before_text = String::from_utf8_lossy(before);
    let after_text = String::from_utf8_lossy(after);
    let token_count_source = if before_count.is_proven() && after_count.is_proven() {
        runtime_proxy_crate::SmartContextTokenCountSource::TokenizerCounted
    } else {
        runtime_proxy_crate::SmartContextTokenCountSource::Estimated
    };
    runtime_proxy_crate::smart_context_regression_self_check(
        runtime_proxy_crate::SmartContextRegressionSelfCheckInput {
            exactness_guard,
            before_hash: runtime_proxy_crate::smart_context_hash_text(&before_text),
            after_hash: runtime_proxy_crate::smart_context_hash_text(&after_text),
            before_tokens: before_count.tokens,
            after_tokens: after_count.tokens,
            token_count_source,
            future_retrieval_overhead_tokens: 0,
            injected_protocol_overhead_tokens: 0,
            expected_recovery_overhead_tokens: 0,
            before_critical_signal_count: critical_signal_check.before.total(),
            after_critical_signal_count: critical_signal_check.after.total(),
            missing_rehydrate_refs,
            unresolved_rehydrate_refs_are_segment_local: false,
        },
    )
}

pub(super) fn runtime_smart_context_fallback_exact_reason(
    regression_check: &runtime_proxy_crate::SmartContextRegressionSelfCheck,
    critical_signal_check: prodex_context::CriticalSignalSelfCheck,
    stats: &RuntimeSmartContextTransformStats,
) -> Option<&'static str> {
    use runtime_proxy_crate::SmartContextRegressionSelfCheckReason as Reason;

    if critical_signal_check.has_loss() {
        return Some("critical_signal_loss");
    }
    if runtime_smart_context_is_rehydrate_only(stats)
        || regression_check.decision
            == runtime_proxy_crate::SmartContextRegressionSelfCheckDecision::Pass
    {
        return None;
    }
    Some(
        [
            (Reason::CriticalSignalDropped, "critical_signal_loss"),
            (Reason::MissingRehydrateRefs, "missing_rehydrate_refs"),
            (
                Reason::ExactnessRequiredButPayloadChanged,
                "exactness_required",
            ),
            (Reason::EmptyAfterPayload, "empty_after_payload"),
            (
                Reason::TokenSavingsBelowSafetyMargin,
                "token_savings_below_safety_margin",
            ),
            (
                Reason::TokenizerEstimateNotEligible,
                "unsupported_tokenizer",
            ),
        ]
        .into_iter()
        .find_map(|(reason, label)| regression_check.reasons.contains(&reason).then_some(label))
        .unwrap_or("token_budget_did_not_improve"),
    )
}

pub(super) fn runtime_smart_context_is_rehydrate_only(
    stats: &RuntimeSmartContextTransformStats,
) -> bool {
    stats.rehydrated_refs > 0
        && stats.tool_outputs_condensed == 0
        && stats.duplicate_texts == 0
        && stats.cross_turn_duplicate_texts == 0
        && stats.repeat_tool_output_refs == 0
        && stats.static_context_deltas == 0
}

pub(super) fn runtime_smart_context_tier_label(
    tier: runtime_proxy_crate::SmartContextTokenBudgetTier,
) -> &'static str {
    match tier {
        runtime_proxy_crate::SmartContextTokenBudgetTier::Exact => "exact",
        runtime_proxy_crate::SmartContextTokenBudgetTier::Large => "large",
        runtime_proxy_crate::SmartContextTokenBudgetTier::Condensed => "condensed",
        runtime_proxy_crate::SmartContextTokenBudgetTier::Minimal => "minimal",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_projection_preserves_nested_escaped_text_roles_and_round_trip() {
        let text = "\0line \"quoted\" 🧭\n".repeat(96);
        let original = serde_json::json!({"input": [
            {"role": "system", "content": text},
            {"role": "developer", "content": text},
            {"type":"function_call_output", "call_id":"first", "output":[{"type":"input_text", "text":text}, {"type":"input_text", "text":text}]},
            {"type":"custom_tool_call_output", "call_id":"second", "output":text},
        ]});
        let mut candidate = original.clone();
        let mut stats = RuntimeSmartContextTransformStats::default();
        assert!(runtime_smart_context_has_duplicate_input_text(&candidate));
        runtime_smart_context_dedupe_input_text_within_request(&mut candidate, &mut stats);
        assert_eq!(stats.duplicate_texts, 1);
        for index in 0..3 {
            assert_eq!(candidate["input"][index], original["input"][index]);
        }
        let marker = candidate["input"][3]["output"].as_str().unwrap();
        assert_eq!(
            marker,
            format!(
                "[prodex-context-ref v=1 source=original-input[2] digest={} bytes={}]",
                runtime_proxy_crate::smart_context_hash_text(&text),
                text.len(),
            )
        );
        runtime_smart_context_append_inline_reference_protocol(&mut candidate, &stats);
        let mut expanded =
            runtime_smart_context_expand_inline_references(&original, &candidate).unwrap();
        assert!(runtime_smart_context_inline_reference_round_trip_is_exact(
            &original,
            &mut expanded
        ));
        assert_eq!(expanded, original);
        candidate["input"][3]["output"] = serde_json::json!(format!(
            "[prodex-context-ref v=1 source=original-input[18446744073709551616] digest={} bytes={}]",
            runtime_proxy_crate::smart_context_hash_text(&text),
            text.len(),
        ));
        assert!(runtime_smart_context_expand_inline_references(&original, &candidate).is_none());
    }

    #[test]
    fn inline_probe_limit_does_not_invent_rewrite_candidates() {
        let mut value = serde_json::json!({"input": (0..257).map(|index| {
            serde_json::json!({"type":"function_call_output", "call_id":format!("call_{index}"), "output": format!("{index}: {}", "unique tool data ".repeat(80))})
        }).collect::<Vec<_>>()});
        let original = value.clone();
        let mut stats = RuntimeSmartContextTransformStats::default();
        assert!(runtime_smart_context_has_duplicate_input_text(&value));
        runtime_smart_context_dedupe_input_text_within_request(&mut value, &mut stats);
        assert_eq!(value, original);
        assert_eq!(stats.duplicate_texts, 0);
    }

    #[test]
    fn duplicate_admission_requires_exact_text_in_distinct_input_items() {
        let text = "same exact tool output".repeat(64);
        let duplicate = serde_json::json!({"input": [
            {"type":"function_call_output", "call_id":"call_a", "output": text.clone()},
            {"type":"function_call_output", "call_id":"call_a", "output": text.clone()},
        ]});
        assert!(runtime_smart_context_has_duplicate_input_text(&duplicate));

        let same_item =
            serde_json::json!({"input": [{"first": text.clone(), "second": text.clone()}]});
        assert!(!runtime_smart_context_has_duplicate_input_text(&same_item));

        let distinct = serde_json::json!({"input": [
            {"type":"function_call_output", "call_id":"call_b", "output": text},
            {"type":"function_call_output", "call_id":"call_b", "output": "different tool output".repeat(64)},
        ]});
        assert!(!runtime_smart_context_has_duplicate_input_text(&distinct));
    }

    #[test]
    fn inline_reference_round_trip_requires_exact_restoration() {
        let text = "same exact tool output".repeat(64);
        let original = serde_json::json!({
            "model": "gpt-5.4",
            "input": [{"type":"function_call_output", "call_id":"call_a", "output": text.clone()}, {"type":"function_call_output", "call_id":"call_b", "output": text}],
        });
        let mut candidate = original.clone();
        let mut stats = RuntimeSmartContextTransformStats::default();
        runtime_smart_context_dedupe_input_text_within_request(&mut candidate, &mut stats);
        assert!(runtime_smart_context_append_inline_reference_protocol(
            &mut candidate,
            &stats,
        ));

        let mut expanded =
            runtime_smart_context_expand_inline_references(&original, &candidate).unwrap();
        assert!(runtime_smart_context_inline_reference_round_trip_is_exact(
            &original,
            &mut expanded,
        ));
        assert_eq!(expanded, original);

        let mut tampered =
            runtime_smart_context_expand_inline_references(&original, &candidate).unwrap();
        tampered["model"] = serde_json::json!("other-model");
        assert!(!runtime_smart_context_inline_reference_round_trip_is_exact(
            &original,
            &mut tampered,
        ));
    }

    #[test]
    fn inline_expansion_retains_legacy_digests_and_rejects_changed_references() {
        let original = serde_json::json!({"input": [{"nested": ["hello"]}, "other"]});
        let legacy = "sc:a430d84680aabd0b";
        let marker = format!("{INLINE_REFERENCE_PREFIX}+00] digest={legacy} bytes=+005]");
        let candidate = serde_json::json!({"text": [marker]});
        assert_eq!(
            runtime_smart_context_expand_inline_references(&original, &candidate),
            Some(serde_json::json!({"text": ["hello"]})),
        );
        for marker in [
            format!("[prodex-context-ref v=2 source=original-input[0] digest={legacy} bytes=5]"),
            format!("{INLINE_REFERENCE_PREFIX}1] digest={legacy} bytes=5]"),
            format!("{INLINE_REFERENCE_PREFIX}-1] digest={legacy} bytes=5]"),
            format!("{INLINE_REFERENCE_PREFIX}0] digest={legacy} bytes=18446744073709551616]"),
            format!("{INLINE_REFERENCE_PREFIX}0] digest={legacy} bytes=6]"),
            format!("{INLINE_REFERENCE_PREFIX}0] digest=psc:{legacy} bytes=5]"),
            format!("{INLINE_REFERENCE_PREFIX}0] digest=sc:a430d84680aabd0c bytes=5]"),
            format!("{INLINE_REFERENCE_PREFIX}0] digest=sc:A430D84680AABD0B bytes=5]"),
        ] {
            assert!(
                runtime_smart_context_expand_inline_references(
                    &original,
                    &serde_json::json!([marker]),
                )
                .is_none(),
                "{marker}",
            );
        }
    }
}
