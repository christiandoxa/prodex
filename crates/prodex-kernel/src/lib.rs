#![forbid(unsafe_code)]

//! Deterministic, process-independent operations shared across Prodex crates.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelError {
    InvalidInput,
    InvalidOutput,
    Capacity,
    Structured(KernelIssue),
}

/// A structured semantic issue with a byte range in the original input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KernelIssue {
    pub domain: i64,
    pub kind: i64,
    pub field: i64,
    pub object_index: i64,
    pub byte_offset: i64,
    pub byte_length: i64,
    pub expected: i64,
}

#[test]
fn shared_policy_smoke_checks() {
    assert!(runtime::profile_schedule_self_test());
    assert!(runtime::quota_score_self_test());
    assert!(runtime::smart_context_pressure_snapshot_self_test());
    assert!(provider_constraints::self_test());
    assert!(provider_upstream::self_test());
    assert!(deepseek_local_rewrite::self_test());
    assert!(runtime_decisions::smart_context_token_usage_summary_self_test());
    assert!(rich::rich_self_test());
}

pub mod anthropic_stream_policy;
pub mod app_command_policy;
pub mod chat_tool_name_policy;
pub mod codex_auth_headers;
pub mod confirmation_policy;
pub mod copilot_request_policy;
pub mod deepseek_attempt_policy;
pub mod deepseek_local_rewrite;
pub mod deepseek_stream_policy;
#[path = "json/deepseek_strict_schema.rs"]
mod deepseek_strict_schema;
pub mod gemini_code_assist_policy;
#[path = "provider_constraints/gemini_failure_policy.rs"]
mod gemini_failure_policy;
pub mod gemini_guardrails;
pub mod gemini_internal_instruction;
mod gemini_thinking;
mod gemini_tool_response_order;
pub mod gemini_tooling_policy;
mod json_scan;
pub mod observability;
pub mod profile_ui_policy;
mod provider_boolean_token;
pub mod provider_constraints;
pub mod provider_conversation_policy;
pub mod provider_error_policy;
pub mod provider_registry;
pub mod provider_upstream;
pub mod provider_usage;
pub mod rich;
pub mod rtk_noisy;
#[path = "rtk_noisy/shell.rs"]
mod rtk_shell;
pub mod runtime;
pub mod runtime_broker_continuity;
pub mod runtime_cookie_policy;
pub mod runtime_decisions;
pub mod runtime_lineage;
pub mod runtime_overlay_policy;
pub mod runtime_sse_chunk;
pub mod runtime_state;
pub mod runtime_state_quota;
pub mod session_cli_policy;
pub mod smart_context_artifact_ref;
pub mod smart_context_rewrite_history;
pub mod sse_precommit;
pub mod state_policy;
pub mod super_provider_config;

pub mod launch;

pub mod launch_config;

pub mod json;

pub mod deepseek_messages;
