#[path = "request_shape.rs"]
mod request_shape;
#[path = "request_tools.rs"]
mod request_tools;
#[path = "simple_request.rs"]
mod simple_request;

use super::{
    DEEPSEEK_KERNEL_MAX_BYTES, DEEPSEEK_LARGE_RESPONSE_KERNEL_MAX_BYTES, MojoError,
    RICH_ABI_VERSION, ensure_rich_abi, mojo_mut_pointer_address,
};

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

unsafe extern "C" {
    fn prodex_mojo_deepseek_request_policy_v1(
        abi_version: i64,
        operation: i64,
        input: u64,
        input_length: i64,
        flag: i64,
        scalar: i64,
        output: u64,
    ) -> i64;
}

pub fn deepseek_request_policy(
    operation: DeepSeekRequestPolicyOperation,
    input: &str,
    flag: bool,
    scalar: i64,
) -> Result<DeepSeekRequestPolicyPlan, MojoError> {
    let max_input_bytes = match operation {
        // The simple path accepts up to 16 MiB of normalized replay history.
        DeepSeekRequestPolicyOperation::SimpleRequest => DEEPSEEK_LARGE_RESPONSE_KERNEL_MAX_BYTES,
        _ => DEEPSEEK_KERNEL_MAX_BYTES,
    };
    if input.len() > max_input_bytes || scalar < 0 {
        return Err(MojoError::InvalidInput);
    }
    let boolean_plan = match operation {
        DeepSeekRequestPolicyOperation::RequestFields
        | DeepSeekRequestPolicyOperation::BetaFields
        | DeepSeekRequestPolicyOperation::ResponseFormatShape
        | DeepSeekRequestPolicyOperation::MetadataShape
        | DeepSeekRequestPolicyOperation::WebSearchOptions
        | DeepSeekRequestPolicyOperation::WebSearchContext
        | DeepSeekRequestPolicyOperation::ToolChoice
        | DeepSeekRequestPolicyOperation::ToolsShape
        | DeepSeekRequestPolicyOperation::SimpleRequest => {
            return request_shape::plan(operation, input, flag);
        }
        DeepSeekRequestPolicyOperation::NativeWebSearch => {
            Some(uses_native_web_search(scalar, input)?)
        }
        DeepSeekRequestPolicyOperation::NativeFallbackSafe => Some(native_fallback_safe(input)),
        DeepSeekRequestPolicyOperation::AutoChatFallback => {
            Some(auto_chat_fallback_allowed(scalar)?)
        }
        DeepSeekRequestPolicyOperation::StrictBindingRoute => Some(flag && scalar == 0),
        DeepSeekRequestPolicyOperation::JsonGuidance => {
            Some(request_shape::has_json_guidance(input)?)
        }
        _ => None,
    };
    if let Some(enabled) = boolean_plan {
        return Ok(DeepSeekRequestPolicyPlan {
            tag: i64::from(enabled),
            detail_start: None,
            detail_end: None,
        });
    }

    ensure_rich_abi()?;
    let mut output = [0_i64; 3];
    let status = unsafe {
        prodex_mojo_deepseek_request_policy_v1(
            RICH_ABI_VERSION,
            operation as i64,
            input.as_ptr() as u64,
            i64::try_from(input.len()).map_err(|_| MojoError::InvalidInput)?,
            i64::from(flag),
            scalar,
            mojo_mut_pointer_address(output.as_mut_ptr()),
        )
    };
    if status != 0 {
        return Err(match status {
            4 => MojoError::AbiMismatch,
            1 | 2 => MojoError::InvalidInput,
            _ => MojoError::InvalidOutput,
        });
    }
    let (detail_start, detail_end) = match (output[1], output[2]) {
        (-1, -1) => (None, None),
        (start, end) if start >= 0 && end >= start => {
            let start = usize::try_from(start).map_err(|_| MojoError::InvalidOutput)?;
            let end = usize::try_from(end).map_err(|_| MojoError::InvalidOutput)?;
            if end > input.len() {
                return Err(MojoError::InvalidOutput);
            }
            (Some(start), Some(end))
        }
        _ => return Err(MojoError::InvalidOutput),
    };
    Ok(DeepSeekRequestPolicyPlan {
        tag: output[0],
        detail_start,
        detail_end,
    })
}
