//! Typed, borrowed JSON-tree ABI for complete semantic transforms. JSON wire
//! parsing and compatibility serialization remain outside the Mojo bridge.
mod anthropic_chat_request;
pub use anthropic_chat_request::{AnthropicChatRequestTransform, transform_anthropic_chat_request};
pub(crate) mod chat_tool_names;
mod chat_tools;
pub use chat_tools::transform_chat_tools;
mod openai_chat_response;
pub(crate) mod openai_compat_rtk;
pub(crate) mod openai_mapping_issue;
pub use openai_chat_response::{
    transform_chat_bridge_metadata, transform_chat_bridge_response, transform_chat_bridge_usage,
    transform_deepseek_chat_stream_event, transform_openai_chat_response,
    transform_openai_chat_stream_event,
};
mod openai_chat_request;
pub use openai_chat_request::{
    OpenAiChatRequestTransform, chat_compatible_request_shape_error, transform_openai_chat_request,
};
mod provider_conversation_memory;
pub use provider_conversation_memory::{JsonMemoryLayout, conversation_estimated_bytes};

#[cfg(feature = "mojo-rich")]
mod retry_headers;
#[cfg(feature = "mojo-rich")]
pub use self::retry_headers::runtime_retry_after_json;
mod response_metadata;
pub use self::response_metadata::{
    RuntimeResponseMetadataJsonPlan, runtime_response_event_is_completed,
    runtime_response_metadata_json,
};
mod runtime_proxy_request;
pub use self::runtime_proxy_request::{RuntimeProxyRequestShapePlan, runtime_proxy_request_shape};
mod gemini_grounding;
pub use gemini_grounding::{GeminiGroundingOperation, gemini_grounding};
mod gemini_quota;
#[cfg(feature = "mojo-runtime")]
mod smart_context_static_request;
#[cfg(feature = "mojo-runtime")]
pub use self::smart_context_static_request::{
    smart_context_static_prompt_key, smart_context_static_prompt_role,
};
pub use gemini_quota::{
    GeminiQuotaBodyPlan, GeminiQuotaHttpErrorKind, GeminiRetryCandidate, GeminiRetryCandidateKind,
    GeminiRetryCandidates, GeminiRetryTextKind, gemini_error_normalization_needs_body,
    gemini_normalized_error_json, gemini_quota_body_plan, gemini_quota_http_error_kind,
    gemini_quota_retryable_http_status, gemini_quota_should_rotate, gemini_retry_candidates,
    gemini_retry_delay_max, gemini_retry_text_delay_ms,
};
mod provider_error;
#[cfg(feature = "mojo-rich")]
pub(crate) use self::provider_error::contains_ascii_case_insensitive;
pub use self::provider_error::{
    PROVIDER_ERROR_REJECTION_MAX_INPUT_BYTES, provider_error_codes_json,
    provider_error_message_json, provider_error_rejects_member,
};
mod session_prompt_write;
pub use self::session_prompt_write::{
    SessionPromptWriteJsonCheck, session_prompt_write_json_check,
};
mod session_report;
pub use self::session_report::{
    SessionReportUpdatePlan, session_report_metadata_json, session_report_update_json,
};
#[cfg(feature = "mojo-rich")]
mod deepseek_function_tools;
#[cfg(feature = "mojo-rich")]
mod gemini_tool_descriptions;
#[cfg(feature = "mojo-rich")]
pub use gemini_tool_descriptions::{
    GeminiToolDescriptionOperation, gemini_tool_description_policy,
};
#[cfg(feature = "mojo-rich")]
mod gemini_value_policy;
#[cfg(feature = "mojo-rich")]
pub use gemini_value_policy::{
    GeminiValueOperation, gemini_model_requires_tool_thought_signature,
    gemini_skip_context_path_name, gemini_tool_pattern_parts, gemini_value_projection,
};
mod gemini_contents;
pub use self::gemini_contents::{GeminiContentOperation, gemini_content_hardening};
#[cfg(feature = "mojo-rich")]
pub use deepseek_function_tools::{DeepSeekFunctionToolOperation, deepseek_function_tool_policy};
mod copilot_catalog;
mod kiro_catalog;
pub(crate) mod tree;
pub use self::copilot_catalog::copilot_model_catalog_json;
mod runtime_catalog;
pub use self::kiro_catalog::{
    KiroModelCatalogModel, KiroModelCatalogPlan, kiro_model_catalog_plan,
};
pub use self::runtime_catalog::{
    local_model_uses_chat_completions, runtime_dynamic_catalog_json, runtime_model_catalog_json,
};
#[cfg(feature = "mojo-rich")]
use crate::MojoError;

#[derive(Clone, Copy, Debug)]
#[repr(i64)]
pub enum JsonKind {
    Null,
    False,
    True,
    Number,
    String,
    Array,
    Object,
}

#[derive(Clone, Copy, Debug)]
pub struct JsonNode<'a> {
    pub kind: JsonKind,
    pub first_child: Option<usize>,
    pub next_sibling: Option<usize>,
    pub parent: Option<usize>,
    pub key: &'a str,
    pub text: &'a str,
    pub raw_start: usize,
    pub raw_length: usize,
}

#[derive(Clone, Copy, Debug)]
#[repr(i64)]
pub enum ChatToolOperation {
    Tools,
    Choice,
    WebSearchOptions,
    WithoutWebSearch,
    FlattenName,
}

#[cfg(feature = "mojo-rich")]
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct StringView {
    address: u64,
    length: u64,
}
#[cfg(feature = "mojo-rich")]
impl From<&str> for StringView {
    fn from(value: &str) -> Self {
        Self {
            address: value.as_ptr() as u64,
            length: value.len() as u64,
        }
    }
}
#[cfg(feature = "mojo-rich")]
#[repr(C)]
pub(crate) struct NodeFfi {
    kind: i64,
    first_child: i64,
    next_sibling: i64,
    parent: i64,
    key: StringView,
    text: StringView,
    raw_start: i64,
    raw_length: i64,
}
#[cfg(feature = "mojo-rich")]
const _: () = {
    assert!(std::mem::size_of::<NodeFfi>() == 80);
    assert!(std::mem::align_of::<NodeFfi>() == 8);
    assert!(std::mem::size_of::<StringView>() == 16);
    assert!(std::mem::size_of::<usize>() == 8);
};

#[cfg(feature = "mojo-rich")]
pub(crate) fn signed(value: usize) -> Result<i64, MojoError> {
    i64::try_from(value).map_err(|_| MojoError::InvalidInput)
}
#[cfg(feature = "mojo-rich")]
fn optional_index(value: Option<usize>, count: usize) -> Result<i64, MojoError> {
    match value {
        None => Ok(-1),
        Some(value) if value < count => signed(value),
        _ => Err(MojoError::InvalidInput),
    }
}
#[cfg(feature = "mojo-rich")]
pub(crate) fn ffi_nodes(nodes: &[JsonNode<'_>], raw: &str) -> Result<Vec<NodeFfi>, MojoError> {
    if nodes.is_empty() || nodes.len() > i64::MAX as usize / 80 {
        return Err(MojoError::InvalidInput);
    }
    nodes
        .iter()
        .map(|node| {
            let end = node
                .raw_start
                .checked_add(node.raw_length)
                .ok_or(MojoError::InvalidInput)?;
            raw.get(node.raw_start..end)
                .ok_or(MojoError::InvalidInput)?;
            Ok(NodeFfi {
                kind: node.kind as i64,
                first_child: optional_index(node.first_child, nodes.len())?,
                next_sibling: optional_index(node.next_sibling, nodes.len())?,
                parent: optional_index(node.parent, nodes.len())?,
                key: node.key.into(),
                text: node.text.into(),
                raw_start: signed(node.raw_start)?,
                raw_length: signed(node.raw_length)?,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionReportMetadataPlan {
    pub type_class: i64,
    pub resume_id: Option<(usize, usize)>,
    pub model: Option<(usize, usize)>,
    pub effort: Option<(usize, usize)>,
    pub thread_name: Option<(usize, usize)>,
    pub cwd: Option<(usize, usize)>,
    pub updated_at: Option<(usize, usize)>,
    pub parent_thread_id: Option<(usize, usize)>,
    pub model_provider: Option<(usize, usize)>,
}

#[cfg(test)]
#[path = "json/provider_error_tests.rs"]
mod provider_error_tests;
