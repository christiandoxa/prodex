#[path = "deepseek/events.rs"]
mod events;
#[path = "deepseek/input_item_issue.rs"]
mod input_item_issue;
pub use input_item_issue::deepseek_input_item_issue_message;
#[path = "deepseek/request.rs"]
mod request;
#[path = "deepseek/response.rs"]
mod response;
#[path = "deepseek/stream_projection.rs"]
mod stream_projection;
#[path = "deepseek/tool_items.rs"]
mod tool_items;
#[path = "deepseek/tool_shape_issue.rs"]
mod tool_shape_issue;
pub use tool_shape_issue::deepseek_tool_shape_issue_message;
#[path = "deepseek/replay_item.rs"]
mod replay_item;
pub use replay_item::{
    DeepSeekReplayItemAction, DeepSeekReplayItemFacts, DeepSeekReplayItemKind,
    deepseek_replay_item_action, deepseek_replay_item_kind,
};

use super::{
    MojoError, MojoIssue, RICH_ABI_VERSION, RichStringView, ensure_rich_abi,
    mojo_mut_pointer_address, mojo_pointer_address, view,
};
use crate::json::{JsonKernel, JsonNode, transform_json_with_scratch};
use crate::json_scan::output::JsonOutput;

/// Deterministic DeepSeek request, response, and stream JSON shapes.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeepSeekKernelOperation {
    SystemMessage = 2,
    UserMessage = 3,
    BufferedResponse = 8,
    ResponseCreatedEvent = 9,
    ResponseCompletedEvent = 10,
    OutputItemAddedEvent = 11,
    OutputItemDoneEvent = 12,
    FunctionCallArgumentsDeltaEvent = 13,
    OutputTextDeltaEvent = 14,
    OutputTextItem = 15,
    StreamResponseValue = 16,
    StreamAssistantMessage = 17,
    FunctionCallItem = 18,
    AddedFunctionCallItem = 19,
    ToolSearchItem = 20,
    CustomToolCallItem = 21,
    FunctionCallArgumentsDeltaSource = 22,
    TextDeltaSource = 23,
    ResponseMetadata = 26,
    StrictFunctionSchema = 27,
    PrimitiveRequestFields = 28,
    ReasoningParameters = 29,
    ResponseFormat = 30,
    UserId = 31,
    StreamToolCallDelta = 32,
    StreamChunkMetadata = 33,
    StreamChoiceMetadata = 34,
    StreamChoiceDelta = 35,
    StreamResponseMetadata = 36,
    RawCommonRequest = 37,
    RequestMetadata = 38,
    RawBridgeInputItem = 39,
    ResponseToolCallItem = 40,
    ResponsesHistoryCallId = 42,
    ResponsesHistoryContainsCallId = 43,
    ResponseUsage = 44,
    ResponsesHistorySummary = 45,
    ResponsesContentText = 46,
    ChatRole = 47,
    InputItemValidation = 48,
    ChatAssistantMessages = 49,
    StreamErrorClassification = 50,
    BufferedOutputTextItem = 51,
    StandaloneContextOutput = 52,
}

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

/// Inputs for one bounded DeepSeek JSON transformation.
#[derive(Debug, Clone, Copy)]
pub struct DeepSeekKernelInput<'a> {
    pub operation: DeepSeekKernelOperation,
    pub sequence_number: u64,
    pub created_at: u64,
    pub stream: bool,
    pub response_id: Option<&'a str>,
    pub call_id: Option<&'a str>,
    pub model: Option<&'a str>,
    pub role: Option<&'a str>,
    pub content: Option<&'a str>,
    pub reasoning_content: Option<&'a str>,
    pub name: Option<&'a str>,
    pub namespace: Option<&'a str>,
    pub arguments: Option<&'a str>,
    pub signature: Option<&'a str>,
    pub delta: Option<&'a str>,
    pub messages: Option<&'a str>,
    pub tools: Option<&'a str>,
    pub tool_choice: Option<&'a str>,
    pub extra: Option<&'a str>,
    pub output: Option<&'a str>,
    pub usage: Option<&'a str>,
    pub metadata: Option<&'a str>,
    pub item: Option<&'a str>,
    pub response: Option<&'a str>,
    pub tool_calls: Option<&'a str>,
    pub input: Option<&'a str>,
    pub error_code: Option<&'a str>,
    pub error_message: Option<&'a str>,
}

impl<'a> DeepSeekKernelInput<'a> {
    pub const fn new(operation: DeepSeekKernelOperation) -> Self {
        Self {
            operation,
            sequence_number: 0,
            created_at: 0,
            stream: false,
            response_id: None,
            call_id: None,
            model: None,
            role: None,
            content: None,
            reasoning_content: None,
            name: None,
            namespace: None,
            arguments: None,
            signature: None,
            delta: None,
            messages: None,
            tools: None,
            tool_choice: None,
            extra: None,
            output: None,
            usage: None,
            metadata: None,
            item: None,
            response: None,
            tool_calls: None,
            input: None,
            error_code: None,
            error_message: None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct DeepSeekKernelFfiInput {
    operation: i64,
    sequence_number: u64,
    created_at: u64,
    stream: i64,
    response_id_present: i64,
    call_id_present: i64,
    model_present: i64,
    role_present: i64,
    content_present: i64,
    reasoning_content_present: i64,
    name_present: i64,
    namespace_present: i64,
    arguments_present: i64,
    signature_present: i64,
    delta_present: i64,
    messages_present: i64,
    tools_present: i64,
    tool_choice_present: i64,
    extra_present: i64,
    output_present: i64,
    usage_present: i64,
    metadata_present: i64,
    item_present: i64,
    response_present: i64,
    tool_calls_present: i64,
    input_present: i64,
    error_code_present: i64,
    error_message_present: i64,
    response_id: RichStringView,
    call_id: RichStringView,
    model: RichStringView,
    role: RichStringView,
    content: RichStringView,
    reasoning_content: RichStringView,
    name: RichStringView,
    namespace: RichStringView,
    arguments: RichStringView,
    signature: RichStringView,
    delta: RichStringView,
    messages: RichStringView,
    tools: RichStringView,
    tool_choice: RichStringView,
    extra: RichStringView,
    output: RichStringView,
    usage: RichStringView,
    metadata: RichStringView,
    item: RichStringView,
    response: RichStringView,
    tool_calls: RichStringView,
    input: RichStringView,
    error_code: RichStringView,
    error_message: RichStringView,
}

const _: () = assert!(std::mem::size_of::<DeepSeekKernelFfiInput>() == 608);

unsafe extern "C" {
    fn prodex_deepseek_request_issue_message_v1(
        abi_version: i64,
        issue: i64,
        detail_address: u64,
        detail_length: i64,
        output_address: u64,
        output_capacity: i64,
        written_address: u64,
    ) -> i64;
    fn prodex_mojo_deepseek_kernel_v2(
        abi_version: i64,
        input: u64,
        output: u64,
        output_capacity: i64,
        written: u64,
    ) -> i64;
    fn prodex_mojo_deepseek_request_policy_v1(
        abi_version: i64,
        operation: i64,
        input: u64,
        input_length: i64,
        flag: i64,
        scalar: i64,
        output: u64,
    ) -> i64;
    fn prodex_mojo_deepseek_responses_request_v1(
        abi: i64,
        operation: i64,
        flag: i64,
        nodes: u64,
        count: i64,
        raw: u64,
        raw_length: i64,
        scratch: u64,
        scratch_count: i64,
        measuring: i64,
        output: u64,
        capacity: i64,
        metadata: u64,
    ) -> i64;
}

pub const DEEPSEEK_KERNEL_MAX_BYTES: usize = 4 * 1024 * 1024;
/// Maximum size of one large DeepSeek response payload such as tool arguments.
pub const DEEPSEEK_LARGE_RESPONSE_KERNEL_MAX_BYTES: usize = 16 * 1024 * 1024;
/// Maximum aggregate raw response size used only by metadata extraction.
///
/// The extra normal-kernel allowance covers the JSON envelope around one maximum-sized
/// large response payload without widening any individual field limit.
const DEEPSEEK_RESPONSE_METADATA_MAX_BYTES: usize =
    DEEPSEEK_LARGE_RESPONSE_KERNEL_MAX_BYTES + DEEPSEEK_KERNEL_MAX_BYTES;
const DEEPSEEK_KERNEL_ABI_VERSION: i64 = 6;

fn kernel_view(value: Option<&str>) -> RichStringView {
    value.map(view).unwrap_or_default()
}

fn input_views<'a>(input: &DeepSeekKernelInput<'a>) -> [Option<&'a str>; 24] {
    [
        input.response_id,
        input.call_id,
        input.model,
        input.role,
        input.content,
        input.reasoning_content,
        input.name,
        input.namespace,
        input.arguments,
        input.signature,
        input.delta,
        input.messages,
        input.tools,
        input.tool_choice,
        input.extra,
        input.output,
        input.usage,
        input.metadata,
        input.item,
        input.response,
        input.tool_calls,
        input.input,
        input.error_code,
        input.error_message,
    ]
}

fn input_bytes(input: &DeepSeekKernelInput<'_>) -> Result<usize, MojoError> {
    input_views(input)
        .into_iter()
        .flatten()
        .try_fold(0_usize, |total, value| {
            total
                .checked_add(value.len())
                .ok_or(MojoError::InvalidInput)
        })
}

fn validate_native_view_limits(mut input: DeepSeekKernelInput<'_>) -> Result<(), MojoError> {
    // The aggregate limit already covers the operation's one widened view.
    match input.operation {
        DeepSeekKernelOperation::BufferedResponse => input.output = None,
        DeepSeekKernelOperation::BufferedOutputTextItem => input.delta = None,
        DeepSeekKernelOperation::ResponseToolCallItem => input.arguments = None,
        DeepSeekKernelOperation::ResponseMetadata => input.response = None,
        _ => {}
    }
    if input_views(&input)
        .iter()
        .flatten()
        .any(|value| value.len() > DEEPSEEK_KERNEL_MAX_BYTES)
    {
        return Err(super::issue(8, 1, 0, -1, 0, 1));
    }
    Ok(())
}

fn kernel_output_capacity(
    operation: DeepSeekKernelOperation,
    input_bytes: usize,
) -> Result<usize, MojoError> {
    if operation == DeepSeekKernelOperation::UserId {
        return Ok(512 + 2);
    }
    if operation == DeepSeekKernelOperation::ResponsesHistoryCallId {
        return Ok(input_bytes.max(4));
    }
    if matches!(
        operation,
        DeepSeekKernelOperation::ResponsesHistoryContainsCallId
            | DeepSeekKernelOperation::StandaloneContextOutput
    ) {
        return Ok(8);
    }
    if operation == DeepSeekKernelOperation::ResponseMetadata {
        return input_bytes.checked_add(2048).ok_or(MojoError::InvalidInput);
    }
    let multiplier = match operation {
        DeepSeekKernelOperation::ResponseToolCallItem
        | DeepSeekKernelOperation::BufferedResponse
        | DeepSeekKernelOperation::BufferedOutputTextItem => 6,
        _ => 8,
    };
    input_bytes
        .checked_mul(multiplier)
        .and_then(|value| value.checked_add(2048))
        .ok_or(MojoError::InvalidInput)
}

fn kernel_input_limit(operation: DeepSeekKernelOperation) -> usize {
    match operation {
        DeepSeekKernelOperation::ResponseMetadata => DEEPSEEK_RESPONSE_METADATA_MAX_BYTES,
        DeepSeekKernelOperation::ResponseToolCallItem
        | DeepSeekKernelOperation::BufferedResponse
        | DeepSeekKernelOperation::BufferedOutputTextItem
        | DeepSeekKernelOperation::ResponsesHistoryCallId
        | DeepSeekKernelOperation::ResponsesHistoryContainsCallId => {
            DEEPSEEK_LARGE_RESPONSE_KERNEL_MAX_BYTES
        }
        DeepSeekKernelOperation::ResponsesHistorySummary
        | DeepSeekKernelOperation::ResponsesContentText
        | DeepSeekKernelOperation::ChatAssistantMessages => {
            DEEPSEEK_LARGE_RESPONSE_KERNEL_MAX_BYTES
        }
        DeepSeekKernelOperation::ResponseUsage => DEEPSEEK_KERNEL_MAX_BYTES,
        _ => DEEPSEEK_KERNEL_MAX_BYTES,
    }
}

pub fn deepseek_request_policy(
    operation: DeepSeekRequestPolicyOperation,
    input: &str,
    flag: bool,
    scalar: i64,
) -> Result<DeepSeekRequestPolicyPlan, MojoError> {
    ensure_rich_abi()?;
    let max_input_bytes = match operation {
        DeepSeekRequestPolicyOperation::SimpleRequest => DEEPSEEK_LARGE_RESPONSE_KERNEL_MAX_BYTES,
        _ => DEEPSEEK_KERNEL_MAX_BYTES,
    };
    if input.len() > max_input_bytes || scalar < 0 {
        return Err(MojoError::InvalidInput);
    }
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

/// Runs the complete Responses-to-Chat request plan over a validated JSON tree.
/// The returned JSON is a small adapter envelope containing the transformed body,
/// loss classification, continuation metadata, or a stable rejection reason.
pub fn deepseek_responses_request_transform(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Vec<u8>, MojoError> {
    if raw.len() > DEEPSEEK_KERNEL_MAX_BYTES * 2 + 1024 {
        return Err(MojoError::InvalidInput);
    }
    transform_json_with_scratch(
        nodes,
        raw,
        0,
        false,
        prodex_mojo_deepseek_responses_request_v1 as JsonKernel,
        1,
    )?
    .ok_or(MojoError::InvalidOutput)
}

/// Render the stable DeepSeek request rejection returned by its compiled
/// issue classifier. Rust does not duplicate any issue-to-reason mapping.
pub fn deepseek_request_issue_message(issue: i64, detail: &str) -> Result<String, MojoError> {
    let capacity = detail.len().checked_add(256).ok_or(MojoError::Capacity)?;
    let mut output = vec![0_u8; capacity];
    let mut written = -1_i64;
    let status = unsafe {
        prodex_deepseek_request_issue_message_v1(
            1,
            issue,
            detail.as_ptr() as usize as u64,
            i64::try_from(detail.len()).map_err(|_| MojoError::InvalidInput)?,
            output.as_mut_ptr() as usize as u64,
            i64::try_from(capacity).map_err(|_| MojoError::InvalidInput)?,
            (&mut written as *mut i64) as usize as u64,
        )
    };
    match status {
        0 => {}
        1 => return Err(MojoError::InvalidInput),
        3 => return Err(MojoError::Capacity),
        4 => return Err(MojoError::AbiMismatch),
        _ => return Err(MojoError::InvalidOutput),
    }
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > output.len() {
        return Err(MojoError::InvalidOutput);
    }
    String::from_utf8(output[..written].to_vec()).map_err(|_| MojoError::InvalidOutput)
}

type KernelWriter = fn(&mut JsonOutput, DeepSeekKernelInput<'_>) -> Result<(), MojoError>;

/// Runs one bounded DeepSeek request, response, or stream JSON builder.
pub fn deepseek_kernel(input: DeepSeekKernelInput<'_>) -> Result<Vec<u8>, MojoError> {
    use DeepSeekKernelOperation::*;

    let native: Option<KernelWriter> = match input.operation {
        StreamToolCallDelta => Some(stream_projection::write_tool_call_delta),
        StreamChunkMetadata => Some(stream_projection::write_chunk_metadata),
        StreamChoiceMetadata => Some(stream_projection::write_choice_metadata),
        StreamChoiceDelta => Some(stream_projection::write_choice_delta),
        StreamResponseMetadata => Some(stream_projection::write_response_metadata),
        StreamErrorClassification => Some(stream_projection::write_error),
        ResponseCreatedEvent => Some(events::write_created),
        ResponseCompletedEvent => Some(events::write_completed),
        OutputItemAddedEvent | OutputItemDoneEvent => Some(events::write_output_item),
        FunctionCallArgumentsDeltaEvent => Some(events::write_call_delta),
        OutputTextDeltaEvent => Some(events::write_text_delta),
        FunctionCallArgumentsDeltaSource | TextDeltaSource => Some(events::write_delta_source),
        BufferedResponse => Some(response::write_buffered_response),
        StreamResponseValue => Some(response::write_stream_response),
        StreamAssistantMessage => Some(response::write_chat_assistant),
        BufferedOutputTextItem | OutputTextItem => Some(response::write_output_text),
        FunctionCallItem | AddedFunctionCallItem | ToolSearchItem | CustomToolCallItem => {
            Some(tool_items::write_stream_item)
        }
        ResponseToolCallItem => Some(tool_items::write_response_item),
        SystemMessage | UserMessage => Some(request::write_prompt_message),
        ResponseMetadata => Some(response::write_response_metadata),
        ResponseUsage => Some(response::write_response_usage),
        _ => None,
    };
    let strict_schema = input.operation == StrictFunctionSchema;
    if !strict_schema && native.is_none() {
        ensure_rich_abi()?;
    }
    let input_bytes = input_bytes(&input)?;
    if input_bytes > kernel_input_limit(input.operation) {
        return Err(MojoError::InvalidInput);
    }
    let capacity = kernel_output_capacity(input.operation, input_bytes)?;
    if strict_schema {
        return crate::deepseek_strict_schema::normalize_standalone(
            input.input.unwrap_or_default(),
            capacity,
        );
    }
    if let Some(write) = native {
        if input_bytes > DEEPSEEK_KERNEL_MAX_BYTES {
            validate_native_view_limits(input)?;
        }
        let mut output = JsonOutput::new(capacity);
        let result = write(&mut output, input);
        return output.finish(result);
    }
    let ffi_input = DeepSeekKernelFfiInput {
        operation: input.operation as i64,
        sequence_number: input.sequence_number,
        created_at: input.created_at,
        stream: i64::from(input.stream),
        response_id_present: i64::from(input.response_id.is_some()),
        call_id_present: i64::from(input.call_id.is_some()),
        model_present: i64::from(input.model.is_some()),
        role_present: i64::from(input.role.is_some()),
        content_present: i64::from(input.content.is_some()),
        reasoning_content_present: i64::from(input.reasoning_content.is_some()),
        name_present: i64::from(input.name.is_some()),
        namespace_present: i64::from(input.namespace.is_some()),
        arguments_present: i64::from(input.arguments.is_some()),
        signature_present: i64::from(input.signature.is_some()),
        delta_present: i64::from(input.delta.is_some()),
        messages_present: i64::from(input.messages.is_some()),
        tools_present: i64::from(input.tools.is_some()),
        tool_choice_present: i64::from(input.tool_choice.is_some()),
        extra_present: i64::from(input.extra.is_some()),
        output_present: i64::from(input.output.is_some()),
        usage_present: i64::from(input.usage.is_some()),
        metadata_present: i64::from(input.metadata.is_some()),
        item_present: i64::from(input.item.is_some()),
        response_present: i64::from(input.response.is_some()),
        tool_calls_present: i64::from(input.tool_calls.is_some()),
        input_present: i64::from(input.input.is_some()),
        error_code_present: i64::from(input.error_code.is_some()),
        error_message_present: i64::from(input.error_message.is_some()),
        response_id: kernel_view(input.response_id),
        call_id: kernel_view(input.call_id),
        model: kernel_view(input.model),
        role: kernel_view(input.role),
        content: kernel_view(input.content),
        reasoning_content: kernel_view(input.reasoning_content),
        name: kernel_view(input.name),
        namespace: kernel_view(input.namespace),
        arguments: kernel_view(input.arguments),
        signature: kernel_view(input.signature),
        delta: kernel_view(input.delta),
        messages: kernel_view(input.messages),
        tools: kernel_view(input.tools),
        tool_choice: kernel_view(input.tool_choice),
        extra: kernel_view(input.extra),
        output: kernel_view(input.output),
        usage: kernel_view(input.usage),
        metadata: kernel_view(input.metadata),
        item: kernel_view(input.item),
        response: kernel_view(input.response),
        tool_calls: kernel_view(input.tool_calls),
        input: kernel_view(input.input),
        error_code: kernel_view(input.error_code),
        error_message: kernel_view(input.error_message),
    };
    let mut output = vec![0_u8; capacity];
    let mut written = 0_i64;
    let status = unsafe {
        prodex_mojo_deepseek_kernel_v2(
            DEEPSEEK_KERNEL_ABI_VERSION,
            mojo_pointer_address(&ffi_input),
            mojo_mut_pointer_address(output.as_mut_ptr()),
            i64::try_from(output.len()).map_err(|_| MojoError::InvalidInput)?,
            mojo_mut_pointer_address(&mut written),
        )
    };
    if status != 0 {
        return Err(match status {
            2 => MojoError::Structured(MojoIssue {
                domain: 8,
                kind: 1,
                field: 0,
                object_index: -1,
                byte_offset: 0,
                byte_length: 1,
                expected: 0,
            }),
            3 => MojoError::Capacity,
            4 => MojoError::AbiMismatch,
            1 => MojoError::InvalidInput,
            _ => MojoError::InvalidOutput,
        });
    }
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > output.len() {
        return Err(MojoError::InvalidOutput);
    }
    output.truncate(written);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::{
        DEEPSEEK_KERNEL_MAX_BYTES, DEEPSEEK_RESPONSE_METADATA_MAX_BYTES, DeepSeekKernelOperation,
        kernel_input_limit, kernel_output_capacity,
    };

    #[test]
    fn response_metadata_uses_bounded_large_envelope_capacity() {
        assert_eq!(
            kernel_input_limit(DeepSeekKernelOperation::ResponseMetadata),
            DEEPSEEK_RESPONSE_METADATA_MAX_BYTES
        );
        assert_eq!(
            kernel_output_capacity(
                DeepSeekKernelOperation::ResponseMetadata,
                DEEPSEEK_RESPONSE_METADATA_MAX_BYTES
            ),
            Ok(DEEPSEEK_RESPONSE_METADATA_MAX_BYTES + 2048)
        );
    }

    #[test]
    fn user_id_output_capacity_stays_bounded_for_large_inputs() {
        assert_eq!(
            kernel_output_capacity(DeepSeekKernelOperation::UserId, DEEPSEEK_KERNEL_MAX_BYTES),
            Ok(514)
        );
    }
}

#[cfg(test)]
mod request_issue_message_tests {
    use super::*;

    #[test]
    fn all_deepseek_request_rejection_reasons_are_compiled_mojo_owned() {
        let fixtures = [
            (
                1,
                "DeepSeek does not expose a compatible parallel_tool_calls=false control",
            ),
            (2, "DeepSeek response_format type `` is not supported"),
            (3, "DeepSeek user_id must be a string"),
            (
                4,
                "DeepSeek user_id must use only letters, numbers, underscores, or dashes and be at most 512 bytes",
            ),
            (5, "DeepSeek reasoning must be an object"),
            (
                6,
                "DeepSeek reasoning. is not supported by this Responses adapter",
            ),
            (7, "DeepSeek reasoning.effort must be a string"),
            (8, "DeepSeek reasoning_effort must be a string"),
            (9, "DeepSeek reasoning effort is not supported"),
            (10, "DeepSeek temperature must be a number"),
            (11, "DeepSeek top_p must be a number"),
            (12, "DeepSeek max_output_tokens must be a positive integer"),
            (13, "DeepSeek max_tokens must be a positive integer"),
            (
                14,
                "DeepSeek max_completion_tokens must be a positive integer",
            ),
            (15, "DeepSeek logprobs must be a boolean"),
            (16, "DeepSeek top_logprobs must be an integer"),
            (17, "DeepSeek top_logprobs must be <= 20"),
            (18, "DeepSeek top_logprobs requires logprobs=true"),
            (19, "DeepSeek stop must be a string or array of strings"),
            (20, "DeepSeek supports at most 16 stop sequences"),
            (21, "DeepSeek stop sequences must be strings"),
        ];
        for (code, expected) in fixtures {
            assert_eq!(
                deepseek_request_issue_message(code, "").unwrap(),
                expected,
                "{code}"
            );
        }
        assert_eq!(
            deepseek_request_issue_message(2, "json_schema").unwrap(),
            "DeepSeek response_format type `json_schema` is not supported",
        );
        assert_eq!(
            deepseek_request_issue_message(6, "foo.東京🧭").unwrap(),
            "DeepSeek reasoning.foo.東京🧭 is not supported by this Responses adapter",
        );
    }

    #[test]
    fn deepseek_issue_message_abi_rejects_invalid_modes_and_buffers_before_output() {
        let detail = b"json_schema";
        let source = detail.as_ptr() as usize as u64;
        let mut output = [81_u8; 128];
        let mut written = 91_i64;
        let target = output.as_mut_ptr() as usize as u64;
        let count = (&mut written as *mut i64) as usize as u64;
        let call = |version, issue, source_ptr, length, out, capacity, count_ptr| unsafe {
            prodex_deepseek_request_issue_message_v1(
                version, issue, source_ptr, length, out, capacity, count_ptr,
            )
        };
        assert_eq!(call(2, 1, source, 11, target, 128, count), 4);
        assert_eq!(call(1, 0, source, 11, target, 128, count), 1);
        assert_eq!(call(1, 22, source, 11, target, 128, count), 1);
        assert_eq!(call(1, 2, 0, 11, target, 128, count), 1);
        assert_eq!(call(1, 2, source, -1, target, 128, count), 1);
        assert_eq!(call(1, 2, source, 11, 0, 128, count), 1);
        assert_eq!(call(1, 2, source, 11, target, 128, 0), 1);
        let invalid = [0xff_u8];
        assert_eq!(
            call(
                1,
                2,
                invalid.as_ptr() as usize as u64,
                1,
                target,
                128,
                count
            ),
            1
        );
        assert_eq!(output, [81; 128]);
        assert_eq!(written, 91);
        assert_eq!(
            deepseek_request_issue_message(0, ""),
            Err(MojoError::InvalidInput)
        );
        let mut tiny = [0_u8; 1];
        assert_eq!(
            call(
                1,
                1,
                source,
                11,
                tiny.as_mut_ptr() as usize as u64,
                1,
                count
            ),
            3
        );
    }
}

#[cfg(test)]
mod buffered_text_item_tests {
    use super::*;

    #[test]
    fn deepseek_buffered_text_item_uses_the_shared_text_writer() {
        let text = "東京🦀\n\"quoted\"\\";
        let mut buffered =
            DeepSeekKernelInput::new(DeepSeekKernelOperation::BufferedOutputTextItem);
        buffered.delta = Some(text);
        let mut streamed = DeepSeekKernelInput::new(DeepSeekKernelOperation::OutputTextItem);
        streamed.delta = Some(text);
        let buffered_json = deepseek_kernel(buffered).unwrap();
        let streamed_json = deepseek_kernel(streamed).unwrap();
        assert_eq!(buffered_json, streamed_json);
        let encoded = String::from_utf8(buffered_json).unwrap();
        assert!(encoded.contains("\"type\":\"message\""));
        assert!(encoded.contains("\"role\":\"assistant\""));
        assert!(encoded.contains("東京🦀"));
        assert!(encoded.contains(r#"\n\"quoted\"\\"#));
    }

    #[test]
    fn deepseek_buffered_text_item_preserves_large_response_budget_not_stream_limit() {
        let text = "x".repeat(DEEPSEEK_KERNEL_MAX_BYTES + 128);
        let mut buffered =
            DeepSeekKernelInput::new(DeepSeekKernelOperation::BufferedOutputTextItem);
        buffered.delta = Some(&text);
        let mut streamed = DeepSeekKernelInput::new(DeepSeekKernelOperation::OutputTextItem);
        streamed.delta = Some(&text);
        assert_eq!(deepseek_kernel(streamed), Err(MojoError::InvalidInput));
        let encoded = deepseek_kernel(buffered).unwrap();
        let prefix = "{\"type\":\"message\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"";
        let suffix = "\"}]}";
        assert_eq!(encoded.len(), prefix.len() + text.len() + suffix.len());
        assert!(encoded.starts_with(prefix.as_bytes()));
        assert_eq!(
            &encoded[prefix.len()..prefix.len() + text.len()],
            text.as_bytes()
        );
        assert!(encoded.ends_with(suffix.as_bytes()));
        assert_eq!(
            kernel_input_limit(DeepSeekKernelOperation::BufferedOutputTextItem),
            DEEPSEEK_LARGE_RESPONSE_KERNEL_MAX_BYTES,
        );
    }
}
