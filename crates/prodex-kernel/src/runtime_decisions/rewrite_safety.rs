#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartContextJsonShapeViolation {
    DepthLimit,
    NodeLimit,
}

/// Checks the original traversal order, with depth taking precedence on each node.
pub fn smart_context_json_shape_scan(
    depths: &[u64],
    previous_nodes: usize,
) -> Result<Option<SmartContextJsonShapeViolation>, crate::KernelError> {
    const MAX_NODES: usize = 50_000;
    if depths.is_empty()
        || depths.len() > 1_024
        || previous_nodes > MAX_NODES
        || depths.contains(&0)
    {
        return Err(crate::KernelError::InvalidInput);
    }
    for (index, depth) in depths.iter().enumerate() {
        if *depth > 64 {
            return Ok(Some(SmartContextJsonShapeViolation::DepthLimit));
        }
        if previous_nodes + index + 1 > MAX_NODES {
            return Ok(Some(SmartContextJsonShapeViolation::NodeLimit));
        }
    }
    Ok(None)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SmartContextRewriteQualityInput {
    pub upstream_context_errors: u16,
    pub previous_response_not_found: bool,
    pub invalid_tool_call_continuation: bool,
    pub missing_artifact_requests: u16,
    pub repeated_tool_call_count: u16,
    pub model_reread_requests: u16,
    pub corrective_user_messages: u16,
    pub test_or_build_failed_after_rewrite: bool,
    pub task_completed: Option<bool>,
}

#[derive(Debug, Clone, Copy)]
pub struct SmartContextRewriteSamplePolicyInput<'a> {
    pub rewrite_kind: &'a str,
    pub status: &'a str,
    pub fallback: bool,
    pub tokens_before: u64,
    pub tokens_after: u64,
    pub quality: SmartContextRewriteQualityInput,
}

/// None means no sample, Some(false) a risky or fallback sample.
pub fn smart_context_rewrite_sample_policy(
    input: SmartContextRewriteSamplePolicyInput<'_>,
) -> Result<Option<bool>, crate::KernelError> {
    let rewritten = matches!(input.rewrite_kind, "rewritten" | "minified");
    let success = matches!(
        input.status,
        "ok_saved" | "ok_surgical_rehydrate" | "ok_minified"
    );
    let relevant = input.fallback || rewritten || success;
    Ok(relevant.then(|| {
        !input.fallback
            && rewritten
            && success
            && input.tokens_after < input.tokens_before
            && !rewrite_is_risky(input.quality)
    }))
}

pub fn smart_context_rewrite_telemetry_quality_risk(
    input: SmartContextRewriteQualityInput,
) -> Result<bool, crate::KernelError> {
    Ok(rewrite_is_risky(input))
}

fn rewrite_is_risky(input: SmartContextRewriteQualityInput) -> bool {
    input.upstream_context_errors != 0
        || input.previous_response_not_found
        || input.invalid_tool_call_continuation
        || input.missing_artifact_requests != 0
        || input.repeated_tool_call_count != 0
        || input.model_reread_requests != 0
        || input.corrective_user_messages != 0
        || input.test_or_build_failed_after_rewrite
        || input.task_completed == Some(false)
}
