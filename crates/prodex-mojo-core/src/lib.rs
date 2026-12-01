#![allow(unsafe_code)]

//! Safe, stateless wrappers around the Rust-to-Mojo C ABI.
//!
//! This crate owns every unsafe FFI declaration. Callers exchange fixed-width
//! values plus bounded caller-owned byte, text, and output views; Rust and Mojo
//! heap objects never cross the ABI.

pub const MOJO_ACTIVE: bool = cfg!(prodex_mojo_active);
pub const MOJO_REQUIRED: bool = cfg!(prodex_mojo_required);
pub const MOJO_VERSION: Option<&str> = option_env!("PRODEX_MOJO_VERSION");

#[cfg(any(
    feature = "mojo-quota",
    feature = "mojo-runtime",
    feature = "mojo-observability",
    all(feature = "mojo-rich", feature = "mojo-routing")
))]
mod text_output;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MojoError {
    InvalidInput,
    InvalidOutput,
    AbiMismatch,
    Capacity,
    Structured(MojoIssue),
}

/// Decode status codes for ABIs where code 2 reports capacity exhaustion.
#[cfg(any(
    feature = "mojo-quota",
    feature = "mojo-runtime",
    feature = "mojo-observability"
))]
fn abi_status(code: i64) -> Result<(), MojoError> {
    match code {
        0 => Ok(()),
        1 => Err(MojoError::InvalidInput),
        2 => Err(MojoError::Capacity),
        4 => Err(MojoError::AbiMismatch),
        _ => Err(MojoError::InvalidOutput),
    }
}

/// A deterministic semantic issue reported by a rich Mojo operation.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MojoIssue {
    pub domain: i64,
    pub kind: i64,
    pub field: i64,
    pub object_index: i64,
    pub byte_offset: i64,
    pub byte_length: i64,
    pub expected: i64,
}

#[cfg(feature = "mojo-core")]
pub fn self_test() -> bool {
    let quota = quota::remaining_percent(Some(42)) == 58
        && quota::window_status(5, true) == 2
        && quota::pressure_band(1, 2) == 2
        && quota::self_test();
    let routing_ok = routing::self_test();
    let profile_schedule_ok = runtime::profile_schedule_self_test();
    let quota_score_ok = runtime::quota_score_self_test();
    let candidate_plan_ok = runtime::candidate_plan_self_test();
    let pressure_snapshot_ok = runtime::smart_context_pressure_snapshot_self_test();
    let rehydrate_plan_ok = runtime_decisions::rehydrate_plan_self_test();
    let quota_aggregation_ok = quota::main_quota_aggregation_self_test();
    let provider_constraints_ok = provider_constraints::self_test();
    let provider_upstream_ok = provider_upstream::self_test();
    let local_rewrite_transport_ok = runtime_local_rewrite_transport::self_test();
    let policy_validation_ok = policy::self_test();
    let deepseek_local_rewrite_ok = deepseek_local_rewrite::self_test();
    let context_ok = context::self_test();
    let tuning_defaults_ok = runtime_decisions::tuning_defaults_self_test();
    let smart_context_usage_ok = runtime_decisions::smart_context_token_usage_summary_self_test();
    let smart_context_policy_ok = runtime_decisions::smart_context_policy_self_test();
    let rich_ok = rich::rich_self_test();
    let runtime_doctor_plan_ok = rich::runtime_doctor_plan_self_test();
    let log_semantics_ok = log::self_test();
    let checks = [
        routing_ok,
        profile_schedule_ok,
        quota_score_ok,
        candidate_plan_ok,
        pressure_snapshot_ok,
        rehydrate_plan_ok,
        quota_aggregation_ok,
        provider_constraints_ok,
        provider_upstream_ok,
        local_rewrite_transport_ok,
        policy_validation_ok,
        deepseek_local_rewrite_ok,
        context_ok,
        tuning_defaults_ok,
        smart_context_usage_ok,
        smart_context_policy_ok,
        rich_ok,
        runtime_doctor_plan_ok,
        log_semantics_ok,
        routing::abi_version().is_ok(),
        quota,
        runtime::pressure_band_for_route(Some((4, 1)), None, 0).is_ok_and(|band| band == 2),
        runtime::smart_context_estimate_tokens_from_body_bytes(7) == 2,
    ];
    #[cfg(test)]
    if checks.iter().any(|check| !check) {
        eprintln!("Mojo self-test checks: {checks:?}");
    }
    checks.into_iter().all(|check| check)
}

#[cfg(all(test, feature = "mojo-core"))]
#[test]
fn compiled_core_self_test_passes() {
    assert!(self_test());
}

#[cfg(feature = "mojo-rich")]
pub mod anthropic_stream_policy;
#[cfg(feature = "mojo-runtime")]
pub mod app_command_policy;
#[cfg(feature = "mojo-runtime")]
pub mod audit_log_policy;
#[cfg(feature = "mojo-rich")]
pub mod chat_tool_name_policy;
#[cfg(feature = "mojo-runtime")]
pub mod cli_presentation;
#[cfg(feature = "mojo-runtime")]
pub mod codex_auth_headers;
#[cfg(feature = "mojo-runtime")]
pub mod codex_config;
#[cfg(feature = "mojo-runtime")]
pub mod confirmation_policy;
#[cfg(feature = "mojo-runtime")]
pub mod context;
#[cfg(feature = "mojo-provider-constraints")]
pub mod copilot_request_policy;
#[cfg(feature = "mojo-runtime")]
pub mod core_file_policy;
#[cfg(feature = "mojo-provider-constraints")]
pub mod deepseek_attempt_policy;
#[cfg(feature = "mojo-rich")]
pub mod deepseek_local_rewrite;
#[cfg(feature = "mojo-rich")]
pub mod deepseek_stream_policy;
#[cfg(feature = "mojo-runtime")]
#[cfg(feature = "mojo-runtime")]
pub mod domain_error_policy;
#[cfg(feature = "mojo-rich")]
pub mod gemini_code_assist_policy;
#[cfg(feature = "mojo-rich")]
pub mod gemini_guardrails;
#[cfg(feature = "mojo-rich")]
pub mod gemini_internal_instruction;
#[cfg(feature = "mojo-rich")]
pub mod gemini_tooling_policy;
#[cfg(feature = "mojo-runtime")]
pub mod info_render;
#[cfg(feature = "mojo-rich")]
pub mod kiro_acp_update_policy;
#[cfg(feature = "mojo-runtime")]
pub mod kiro_environment;
#[cfg(feature = "mojo-runtime")]
pub mod kiro_import_policy;
#[cfg(feature = "mojo-runtime")]
pub mod live_log_record;
#[cfg(feature = "mojo-routing")]
#[cfg(feature = "mojo-rich")]
pub mod log;
#[cfg(feature = "mojo-rich")]
pub mod log_load;
#[cfg(feature = "mojo-runtime")]
pub mod log_throughput_policy;
#[cfg(feature = "mojo-runtime")]
pub mod mcp_stdio_policy;
#[cfg(feature = "mojo-observability")]
pub mod observability;
#[cfg(feature = "mojo-observability")]
pub mod operational_metrics;
#[cfg(feature = "mojo-runtime")]
pub mod optional_tools_policy;
#[cfg(feature = "mojo-runtime")]
pub mod policy;
#[cfg(all(feature = "mojo-runtime", feature = "mojo-rich"))]
pub mod profile_export;
#[cfg(feature = "mojo-runtime")]
pub mod profile_identity;
#[cfg(all(feature = "mojo-runtime", feature = "mojo-rich"))]
#[path = "profile_export/import_lifecycle.rs"]
mod profile_import_lifecycle;
#[cfg(feature = "mojo-runtime")]
pub mod profile_login_policy;
#[cfg(feature = "mojo-runtime")]
pub mod profile_ui_policy;
#[cfg(feature = "mojo-provider-constraints")]
pub mod provider_constraints;
#[cfg(feature = "mojo-runtime")]
pub mod provider_conversation_policy;
#[cfg(feature = "mojo-provider-constraints")]
pub mod provider_error_policy;
#[cfg(feature = "mojo-provider-constraints")]
pub mod provider_registry;
#[cfg(feature = "mojo-runtime")]
pub mod provider_upstream;
#[cfg(feature = "mojo-provider-constraints")]
pub mod provider_usage;
#[cfg(feature = "mojo-quota")]
pub mod quota;
#[cfg(feature = "mojo-quota")]
pub mod quota_pool;
#[cfg(feature = "mojo-runtime")]
pub mod quota_watch_policy;
#[cfg(feature = "mojo-runtime")]
pub mod redaction;
#[cfg(feature = "mojo-rich")]
pub mod rich;
#[cfg(feature = "mojo-routing")]
pub mod routing;
#[cfg(feature = "mojo-provider-constraints")]
pub mod rtk_noisy;
#[cfg(feature = "mojo-runtime")]
pub mod runtime;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_broker_admin;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_broker_continuity;
#[cfg(feature = "mojo-rich")]
pub mod runtime_cookie_policy;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_decisions;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_lineage;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_local_rewrite_transport;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_overlay_policy;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_proxy_body_limit;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_proxy_dispatch;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_repo_map;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_request_target;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_response_forwarding;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_response_header_policy;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_responses_attempt;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_responses_quota;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_route_reason;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_sse_chunk;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_state;
#[cfg(feature = "mojo-runtime")]
pub mod runtime_state_quota;
pub mod secret_policy;
#[cfg(feature = "mojo-runtime")]
pub mod session_cli_policy;
#[cfg(feature = "mojo-runtime")]
pub mod shared_attachment_policy;
#[cfg(feature = "mojo-runtime")]
pub mod shared_history_policy;
#[cfg(feature = "mojo-runtime")]
pub mod smart_context_artifact_ref;
#[cfg(feature = "mojo-runtime")]
pub mod smart_context_markers;
#[cfg(feature = "mojo-runtime")]
pub mod smart_context_model_registry;
#[cfg(feature = "mojo-runtime")]
pub mod smart_context_rewrite_history;
#[cfg(feature = "mojo-runtime")]
pub mod smart_context_symbols;
#[cfg(feature = "mojo-runtime")]
pub mod sse_precommit;
#[cfg(feature = "mojo-runtime")]
pub mod state_policy;
#[cfg(feature = "mojo-runtime")]
pub mod status_resource;
#[cfg(feature = "mojo-runtime")]
pub mod sub_agent_policy;
#[cfg(feature = "mojo-runtime")]
pub mod super_provider_config;
#[cfg(feature = "mojo-runtime")]
pub mod terminal_layout;
#[cfg(feature = "mojo-runtime")]
pub mod transport_failure_policy;
#[cfg(feature = "mojo-runtime")]
pub mod update_notice_policy;
#[cfg(feature = "mojo-runtime")]
pub mod websocket_proxy_policy;
#[cfg(feature = "mojo-runtime")]
pub mod websocket_response_tracking;

#[cfg(feature = "mojo-runtime")]
pub mod launch;

#[cfg(feature = "mojo-runtime")]
pub mod launch_config;

// Runtime thread-index reconciliation shares this ABI; build.rs already links
// the JSON Mojo sources for both runtime and rich feature selections.
#[cfg(any(feature = "mojo-rich", feature = "mojo-runtime"))]
pub mod json;

#[cfg(feature = "mojo-rich")]
pub mod deepseek_messages;
