#[path = "request_shape.rs"]
pub(super) mod request_shape;
#[path = "request_tools.rs"]
mod request_tools;
#[path = "simple_request.rs"]
mod simple_request;

use super::{DEEPSEEK_KERNEL_MAX_BYTES, DEEPSEEK_LARGE_RESPONSE_KERNEL_MAX_BYTES, KernelError};

use crate::deepseek_local_rewrite::{
    auto_chat_fallback_allowed, native_fallback_safe, uses_native_web_search,
};

#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeepSeekRequestPolicyOperation {
    RequestFields = 1,
    BetaFields = 2,
    ReasoningShape = 3,
    SimpleRequest = 4,
    PrimitiveCore = 5,
    TopLogprobs = 6,
    Stop = 7,
    ToolChoice = 8,
    WebSearchOptions = 9,
    WebSearchContext = 10,
    ToolsShape = 11,
    ResponsesRequestParams = 12,
    ResponseFormatShape = 13,
    MetadataShape = 14,
    JsonGuidance = 15,
    NativeWebSearch = 16,
    NativeFallbackSafe = 17,
    AutoChatFallback = 18,
    StrictBindingRoute = 19,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeepSeekRequestPolicyPlan {
    pub tag: i64,
    pub detail_start: Option<usize>,
    pub detail_end: Option<usize>,
}

pub fn deepseek_request_policy(
    operation: DeepSeekRequestPolicyOperation,
    input: &str,
    flag: bool,
    scalar: i64,
) -> Result<DeepSeekRequestPolicyPlan, KernelError> {
    let max_input_bytes = match operation {
        // The simple path accepts up to 16 MiB of normalized replay history.
        DeepSeekRequestPolicyOperation::SimpleRequest => DEEPSEEK_LARGE_RESPONSE_KERNEL_MAX_BYTES,
        _ => DEEPSEEK_KERNEL_MAX_BYTES,
    };
    if input.len() > max_input_bytes || scalar < 0 {
        return Err(KernelError::InvalidInput);
    }
    use DeepSeekRequestPolicyOperation::*;

    let enabled = match operation {
        NativeWebSearch => uses_native_web_search(scalar, input)?,
        NativeFallbackSafe => native_fallback_safe(input),
        AutoChatFallback => auto_chat_fallback_allowed(scalar)?,
        StrictBindingRoute => flag && scalar == 0,
        JsonGuidance => request_shape::has_json_guidance(input)?,
        ReasoningShape => return request_shape::reasoning_plan(input),
        RequestFields
        | BetaFields
        | SimpleRequest
        | PrimitiveCore
        | TopLogprobs
        | Stop
        | ToolChoice
        | WebSearchOptions
        | WebSearchContext
        | ToolsShape
        | ResponsesRequestParams
        | ResponseFormatShape
        | MetadataShape => return request_shape::plan(operation, input, flag),
    };
    Ok(DeepSeekRequestPolicyPlan {
        tag: i64::from(enabled),
        detail_start: None,
        detail_end: None,
    })
}
