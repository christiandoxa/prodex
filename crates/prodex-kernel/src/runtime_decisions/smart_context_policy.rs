#[path = "smart_context_request.rs"]
mod smart_context_request;
pub use smart_context_request::*;

/// Text input to the request-local duplicate-reference planner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartContextDuplicateTextCandidate<'a> {
    pub digest: String,
    pub text: &'a str,
    pub role: &'a str,
    pub input_index: usize,
}

/// Candidate count at which the duplicate precheck preserves its existing fail-open behavior.
pub const SMART_CONTEXT_DUPLICATE_SCAN_MAX_CANDIDATES: usize = 256;
const SMART_CONTEXT_DUPLICATE_PLAN_MAX_CANDIDATES: usize = 50_000;

/// Controls whether duplicate planning finds candidates or returns rewrite targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartContextDuplicateTextMode {
    /// Apply the 256-candidate probe limit and verify full text on digest matches.
    Probe,
    /// Plan replacements using the full digest, matching the request rewrite contract.
    Rewrite,
}

/// Result of probing or planning request-local duplicate text references.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartContextDuplicateTextPlan {
    pub replacement_sources: Vec<Option<usize>>,
    pub candidate_limit_exceeded: bool,
}

pub fn smart_context_duplicate_text_plan(
    inputs: &[SmartContextDuplicateTextCandidate<'_>],
    mode: SmartContextDuplicateTextMode,
) -> Result<SmartContextDuplicateTextPlan, crate::KernelError> {
    if inputs.len() > SMART_CONTEXT_DUPLICATE_PLAN_MAX_CANDIDATES
        || inputs
            .iter()
            .any(|input| i64::try_from(input.input_index).is_err())
    {
        return Err(crate::KernelError::InvalidInput);
    }
    let mut replacement_sources = vec![None; inputs.len()];
    let mut sources = std::collections::HashMap::new();
    let mut eligible = 0;
    for (input, replacement) in inputs.iter().zip(&mut replacement_sources) {
        if input.text.len() > i32::MAX as usize || input.role.len() > i32::MAX as usize {
            return Err(crate::KernelError::InvalidInput);
        }
        if input.text.len() < 1_024 || matches!(input.role, "system" | "developer") {
            continue;
        }
        let digest = match mode {
            SmartContextDuplicateTextMode::Probe => {
                eligible += 1;
                if eligible > SMART_CONTEXT_DUPLICATE_SCAN_MAX_CANDIDATES {
                    replacement_sources.fill(None);
                    return Ok(SmartContextDuplicateTextPlan {
                        replacement_sources,
                        candidate_limit_exceeded: true,
                    });
                }
                ""
            }
            SmartContextDuplicateTextMode::Rewrite => {
                let hex = input
                    .digest
                    .strip_prefix("sc2:")
                    .ok_or(crate::KernelError::InvalidInput)?;
                if hex.len() != 64
                    || !hex
                        .bytes()
                        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
                {
                    return Err(crate::KernelError::InvalidInput);
                }
                input.digest.as_str()
            }
        };
        let source = *sources
            .entry((digest, input.text))
            .or_insert(input.input_index);
        if source > input.input_index {
            return Err(crate::KernelError::InvalidOutput);
        }
        *replacement = (source < input.input_index).then_some(source);
    }
    Ok(SmartContextDuplicateTextPlan {
        replacement_sources,
        candidate_limit_exceeded: false,
    })
}

#[cfg(test)]
mod duplicate_text_tests {
    use super::*;

    fn candidate<'a>(
        digest: &str,
        text: &'a str,
        input_index: usize,
    ) -> SmartContextDuplicateTextCandidate<'a> {
        SmartContextDuplicateTextCandidate {
            digest: digest.to_string(),
            text,
            role: "user",
            input_index,
        }
    }

    fn candidate_with_role<'a>(
        digest: &str,
        text: &'a str,
        role: &'a str,
        input_index: usize,
    ) -> SmartContextDuplicateTextCandidate<'a> {
        SmartContextDuplicateTextCandidate {
            digest: digest.to_string(),
            text,
            role,
            input_index,
        }
    }

    #[test]
    fn smart_context_duplicate_text_plan_keeps_first_input_source() {
        let digest = format!("sc2:{}", "0".repeat(64));
        let text = "same ".repeat(300);
        let candidates = [
            candidate(&digest, &text, 0),
            candidate(&digest, &text, 0),
            candidate(&digest, &text, 1),
            candidate(&digest, &text, 2),
        ];

        let plan =
            smart_context_duplicate_text_plan(&candidates, SmartContextDuplicateTextMode::Rewrite)
                .unwrap();

        assert_eq!(plan.replacement_sources, vec![None, None, Some(0), Some(0)]);
        assert!(!plan.candidate_limit_exceeded);
    }

    #[test]
    fn smart_context_duplicate_plan_handles_digest_bucket_collisions() {
        let digest_prefix = format!("sc2:{}", "a".repeat(16));
        let first_digest = format!("{digest_prefix}{}", "0".repeat(48));
        let colliding_digest = format!("{digest_prefix}{}", "1".repeat(48));
        let text = "long text ".repeat(110);
        let different_text = "different long text ".repeat(60);
        let candidates = [
            candidate(&first_digest, &text, 0),
            candidate(&colliding_digest, &different_text, 1),
            candidate(&first_digest, &text, 2),
        ];

        let plan =
            smart_context_duplicate_text_plan(&candidates, SmartContextDuplicateTextMode::Rewrite)
                .unwrap();

        assert_eq!(plan.replacement_sources, vec![None, None, Some(0)]);
    }

    #[test]
    fn smart_context_duplicate_rewrite_checks_text_after_digest_match() {
        let digest = format!("sc2:{}", "1".repeat(64));
        let same = "same exact text ".repeat(80);
        let different = "different text ".repeat(80);
        let candidates = [
            candidate(&digest, &same, 0),
            candidate(&digest, &different, 1),
            candidate(&digest, &same, 2),
        ];

        let plan =
            smart_context_duplicate_text_plan(&candidates, SmartContextDuplicateTextMode::Rewrite)
                .unwrap();

        assert_eq!(plan.replacement_sources, vec![None, None, Some(0)]);
    }

    #[test]
    fn smart_context_duplicate_probe_checks_text_after_digest_match() {
        let digest = format!("sc2:{}", "1".repeat(64));
        let same = "same ".repeat(300);
        let different = "different ".repeat(200);
        let candidates = [
            candidate(&digest, &same, 0),
            candidate(&digest, &different, 1),
            candidate(&digest, &same, 2),
        ];

        let plan =
            smart_context_duplicate_text_plan(&candidates, SmartContextDuplicateTextMode::Probe)
                .unwrap();

        assert_eq!(plan.replacement_sources, vec![None, None, Some(0)]);
        assert!(!plan.candidate_limit_exceeded);
    }

    #[test]
    fn smart_context_duplicate_probe_stops_at_candidate_limit() {
        let text = "x".repeat(1024);
        let candidates = (0..=SMART_CONTEXT_DUPLICATE_SCAN_MAX_CANDIDATES)
            .map(|input_index| candidate("", &text, input_index))
            .collect::<Vec<_>>();

        let plan =
            smart_context_duplicate_text_plan(&candidates, SmartContextDuplicateTextMode::Probe)
                .unwrap();

        assert!(plan.candidate_limit_exceeded);
        assert!(plan.replacement_sources.iter().all(Option::is_none));
    }

    #[test]
    fn smart_context_duplicate_rewrite_skips_static_prompt_roles() {
        let digest = format!("sc2:{}", "3".repeat(64));
        let text = "static instruction ".repeat(80);
        let candidates = [
            candidate_with_role(&digest, &text, "system", 0),
            candidate_with_role(&digest, &text, "developer", 1),
            candidate_with_role(&digest, &text, "user", 2),
        ];

        let plan =
            smart_context_duplicate_text_plan(&candidates, SmartContextDuplicateTextMode::Rewrite)
                .unwrap();

        assert_eq!(plan.replacement_sources, vec![None, None, None]);
    }

    #[test]
    fn smart_context_duplicate_rewrite_accepts_long_non_prompt_roles() {
        let digest = format!("sc2:{}", "4".repeat(64));
        let text = "long text ".repeat(110);
        let role = "other".repeat(103);
        let candidates = [candidate_with_role(&digest, &text, &role, 0)];

        assert!(
            smart_context_duplicate_text_plan(&candidates, SmartContextDuplicateTextMode::Rewrite)
                .is_ok()
        );
    }

    #[test]
    fn smart_context_duplicate_rewrite_rejects_more_than_json_node_ceiling() {
        let digest = format!("sc2:{}", "2".repeat(64));
        let candidates = vec![candidate(&digest, "text", 0); 50_001];

        assert_eq!(
            smart_context_duplicate_text_plan(&candidates, SmartContextDuplicateTextMode::Rewrite,),
            Err(crate::KernelError::InvalidInput)
        );
    }
}
