use super::{
    MojoError, MojoIssue, RICH_ABI_VERSION, RichStringView, ensure_rich_abi,
    mojo_mut_pointer_address, mojo_pointer_address, view,
};
use crate::json_scan::output::JsonOutput;

#[path = "gemini_chat_assistant.rs"]
mod chat_assistant;
#[path = "gemini_response/envelope.rs"]
mod envelope;
#[path = "gemini_response/events.rs"]
mod events;
#[path = "gemini_response/payload.rs"]
mod payload;
#[path = "gemini_response/status.rs"]
mod status;
#[path = "gemini_response/stream_ids.rs"]
mod stream_ids;
pub use chat_assistant::{
    GEMINI_CHAT_ASSISTANT_MAX_INPUT_BYTES, GeminiChatAssistantResponseOperation,
    gemini_chat_assistant_response_kernel,
};
pub(super) use chat_assistant::{first_candidate, parts};

/// Deterministic JSON shapes emitted by the Gemini response kernel.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeminiResponseKernelOperation {
    ResponseCreated = 1,
    ResponseCompleted = 2,
    ResponseIncomplete = 3,
    ResponseMetadata = 4,
    OutputItemAdded = 5,
    OutputItemDone = 6,
    FunctionCallArgumentsDelta = 7,
    OutputTextDelta = 8,
    ReasoningSummaryPartAdded = 9,
    ReasoningSummaryTextDelta = 10,
    TextSource = 11,
    ReasoningSource = 12,
    FunctionCallSource = 13,
    OutputTextContent = 14,
    MessageItem = 15,
    OutputMessageItem = 16,
    ResponseValue = 17,
    FunctionCallItem = 18,
    RawFunctionCallItem = 19,
    AddedFunctionCallItem = 20,
    ChatFunctionCallItem = 21,
    ResponseUsage = 22,
    StreamTextDelta = 23,
    StreamReasoningDelta = 24,
    FunctionCallArgumentsDeltaWithoutSequence = 25,
    BufferedResponse = 26,
    StreamAssistantMessage = 29,
    StreamOutputItems = 30,
    ToolSearchCallItem = 31,
    CustomToolCallItem = 32,
    FinishReasonFailure = 33,
    FinishReasonIncomplete = 34,
    PromptFeedbackFailure = 35,
    StreamFunctionCallDelta = 36,
    StreamToolCall = 37,
    StreamOutputTextItemId = 38,
    StreamMediaItemId = 39,
    StreamCitationItemId = 40,
    StreamFallbackResponseId = 41,
    StreamFallbackToolCallId = 42,
    StreamShouldEmitArgumentsDelta = 43,
    StreamResponseId = 44,
    StreamEventTransform = 46,
    StreamCompletedToolCallItem = 47,
    RawResponseUsage = 49,
    RawResponseMetadata = 50,
    StreamModel = 51,
    StreamToolCallIds = 52,
    StreamAddedToolCallItem = 53,
    StreamChunkMetadata = 54,
    RawFinishReason = 55,
    FunctionCallArgumentsDeltaWithThoughtSignature = 48,
    ConformancePreservesResponseIds = 56,
    NormalizeResponseEnvelope = 57,
}

/// Inputs for one bounded Gemini response or stream JSON shape.
#[derive(Debug, Clone, Copy)]
pub struct GeminiResponseKernelInput<'a> {
    pub operation: GeminiResponseKernelOperation,
    pub sequence_number: u64,
    pub created_at: u64,
    pub summary_index: u64,
    pub prompt_token_count: u64,
    pub candidate_token_count: u64,
    pub total_token_count: u64,
    pub total_token_count_present: i64,
    pub cached_content_token_count: u64,
    pub thoughts_token_count: u64,
    pub tool_use_prompt_token_count: u64,
    pub response_id: Option<&'a str>,
    pub call_id: Option<&'a str>,
    pub model: Option<&'a str>,
    pub usage: Option<&'a str>,
    pub metadata: Option<&'a str>,
    pub signature: Option<&'a str>,
    pub namespace: Option<&'a str>,
    pub name: Option<&'a str>,
    pub delta: Option<&'a str>,
    pub reason: Option<&'a str>,
    pub message: Option<&'a str>,
    pub item: Option<&'a str>,
    pub response: Option<&'a str>,
    pub content: Option<&'a str>,
    pub output: Option<&'a str>,
    pub arguments: Option<&'a str>,
    pub created_at_present: bool,
    pub include_empty_usage: bool,
    pub include_empty_metadata: bool,
    pub citations: Option<&'a str>,
    pub reason_present: bool,
}

impl<'a> GeminiResponseKernelInput<'a> {
    pub const fn new(operation: GeminiResponseKernelOperation) -> Self {
        Self {
            operation,
            sequence_number: 0,
            created_at: 0,
            summary_index: 0,
            prompt_token_count: 0,
            candidate_token_count: 0,
            total_token_count: 0,
            total_token_count_present: 0,
            cached_content_token_count: 0,
            thoughts_token_count: 0,
            tool_use_prompt_token_count: 0,
            response_id: None,
            call_id: None,
            model: None,
            usage: None,
            metadata: None,
            signature: None,
            namespace: None,
            name: None,
            delta: None,
            reason: None,
            message: None,
            item: None,
            response: None,
            content: None,
            output: None,
            arguments: None,
            created_at_present: false,
            include_empty_usage: false,
            include_empty_metadata: false,
            citations: None,
            reason_present: false,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct GeminiResponseKernelFfiInput {
    operation: i64,
    sequence_number: u64,
    created_at: u64,
    summary_index: u64,
    prompt_token_count: u64,
    candidate_token_count: u64,
    total_token_count: u64,
    total_token_count_present: i64,
    cached_content_token_count: u64,
    thoughts_token_count: u64,
    tool_use_prompt_token_count: u64,
    response_id_present: i64,
    call_id_present: i64,
    model_present: i64,
    usage_present: i64,
    metadata_present: i64,
    signature_present: i64,
    namespace_present: i64,
    response_id: RichStringView,
    call_id: RichStringView,
    name: RichStringView,
    delta: RichStringView,
    reason: RichStringView,
    message: RichStringView,
    item: RichStringView,
    metadata: RichStringView,
    response: RichStringView,
    content: RichStringView,
    output: RichStringView,
    model: RichStringView,
    usage: RichStringView,
    signature: RichStringView,
    namespace: RichStringView,
    arguments: RichStringView,
    created_at_present: i64,
    include_empty_usage: i64,
    include_empty_metadata: i64,
    citations: RichStringView,
    reason_present: i64,
}

const _: () = assert!(std::mem::size_of::<GeminiResponseKernelFfiInput>() == 448);

/// Input limit for the versioned buffered-response kernel.
pub const GEMINI_BUFFERED_RESPONSE_MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;
const GEMINI_RAW_RESPONSE_MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;
const GEMINI_BUFFERED_RESPONSE_ABI_VERSION: i64 = 2;

unsafe extern "C" {
    fn prodex_mojo_gemini_response_kernel_v1(
        abi_version: i64,
        input: u64,
        output: u64,
        output_capacity: i64,
        written: u64,
    ) -> i64;
    fn prodex_mojo_gemini_buffered_response_kernel_v2(
        abi_version: i64,
        input: u64,
        output: u64,
        output_capacity: i64,
        written: u64,
    ) -> i64;
}

const GEMINI_KERNEL_MAX_BYTES: usize = 4 * 1024 * 1024;

fn gemini_kernel_view(value: Option<&str>) -> RichStringView {
    value.map(view).unwrap_or_default()
}

fn gemini_kernel_operation(operation: GeminiResponseKernelOperation) -> i64 {
    match operation {
        GeminiResponseKernelOperation::ResponseCreated => 1,
        GeminiResponseKernelOperation::ResponseCompleted => 2,
        GeminiResponseKernelOperation::ResponseIncomplete => 3,
        GeminiResponseKernelOperation::ResponseMetadata => 4,
        GeminiResponseKernelOperation::OutputItemAdded => 5,
        GeminiResponseKernelOperation::OutputItemDone => 6,
        GeminiResponseKernelOperation::FunctionCallArgumentsDelta => 7,
        GeminiResponseKernelOperation::OutputTextDelta => 8,
        GeminiResponseKernelOperation::ReasoningSummaryPartAdded => 9,
        GeminiResponseKernelOperation::ReasoningSummaryTextDelta => 10,
        GeminiResponseKernelOperation::TextSource => 11,
        GeminiResponseKernelOperation::ReasoningSource => 12,
        GeminiResponseKernelOperation::FunctionCallSource => 13,
        GeminiResponseKernelOperation::OutputTextContent => 14,
        GeminiResponseKernelOperation::MessageItem => 15,
        GeminiResponseKernelOperation::OutputMessageItem => 16,
        GeminiResponseKernelOperation::ResponseValue => 17,
        GeminiResponseKernelOperation::FunctionCallItem => 18,
        GeminiResponseKernelOperation::RawFunctionCallItem => 19,
        GeminiResponseKernelOperation::AddedFunctionCallItem => 20,
        GeminiResponseKernelOperation::ChatFunctionCallItem => 21,
        GeminiResponseKernelOperation::ResponseUsage => 22,
        GeminiResponseKernelOperation::StreamTextDelta => 23,
        GeminiResponseKernelOperation::StreamReasoningDelta => 24,
        GeminiResponseKernelOperation::FunctionCallArgumentsDeltaWithoutSequence => 25,
        GeminiResponseKernelOperation::BufferedResponse => 26,
        GeminiResponseKernelOperation::StreamAssistantMessage => 29,
        GeminiResponseKernelOperation::StreamOutputItems => 30,
        GeminiResponseKernelOperation::ToolSearchCallItem => 31,
        GeminiResponseKernelOperation::CustomToolCallItem => 32,
        GeminiResponseKernelOperation::FinishReasonFailure => 33,
        GeminiResponseKernelOperation::FinishReasonIncomplete => 34,
        GeminiResponseKernelOperation::PromptFeedbackFailure => 35,
        GeminiResponseKernelOperation::StreamFunctionCallDelta => 36,
        GeminiResponseKernelOperation::StreamToolCall => 37,
        GeminiResponseKernelOperation::StreamOutputTextItemId => 38,
        GeminiResponseKernelOperation::StreamMediaItemId => 39,
        GeminiResponseKernelOperation::StreamCitationItemId => 40,
        GeminiResponseKernelOperation::StreamFallbackResponseId => 41,
        GeminiResponseKernelOperation::StreamFallbackToolCallId => 42,
        GeminiResponseKernelOperation::StreamShouldEmitArgumentsDelta => 43,
        GeminiResponseKernelOperation::StreamResponseId => 44,
        GeminiResponseKernelOperation::StreamEventTransform => 46,
        GeminiResponseKernelOperation::StreamCompletedToolCallItem => 47,
        GeminiResponseKernelOperation::RawResponseUsage => 49,
        GeminiResponseKernelOperation::RawResponseMetadata => 50,
        GeminiResponseKernelOperation::StreamModel => 51,
        GeminiResponseKernelOperation::StreamToolCallIds => 52,
        GeminiResponseKernelOperation::StreamAddedToolCallItem => 53,
        GeminiResponseKernelOperation::StreamChunkMetadata => 54,
        GeminiResponseKernelOperation::RawFinishReason => 55,
        GeminiResponseKernelOperation::FunctionCallArgumentsDeltaWithThoughtSignature => 48,
        GeminiResponseKernelOperation::ConformancePreservesResponseIds => 56,
        GeminiResponseKernelOperation::NormalizeResponseEnvelope => 57,
    }
}

fn gemini_kernel_input_bytes(input: &GeminiResponseKernelInput<'_>) -> Result<usize, MojoError> {
    let views = [
        input.response_id,
        input.call_id,
        input.model,
        input.usage,
        input.metadata,
        input.signature,
        input.namespace,
        input.name,
        input.delta,
        input.reason,
        input.message,
        input.item,
        input.response,
        input.content,
        input.output,
        input.arguments,
        input.citations,
    ];
    views.iter().flatten().try_fold(0_usize, |total, value| {
        total
            .checked_add(value.len())
            .ok_or(MojoError::InvalidInput)
    })
}

/// Buffered-response kernel errors, including its explicit size ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeminiBufferedResponseError {
    InputTooLarge,
    Kernel(MojoError),
}

/// Assembles a buffered Gemini response with the version 2 Mojo ABI.
pub fn gemini_buffered_response_kernel(
    input: GeminiResponseKernelInput<'_>,
) -> Result<Vec<u8>, GeminiBufferedResponseError> {
    if input.operation != GeminiResponseKernelOperation::BufferedResponse {
        return Err(GeminiBufferedResponseError::Kernel(MojoError::InvalidInput));
    }
    ensure_rich_abi().map_err(GeminiBufferedResponseError::Kernel)?;
    let input_bytes =
        gemini_kernel_input_bytes(&input).map_err(GeminiBufferedResponseError::Kernel)?;
    if input_bytes > GEMINI_BUFFERED_RESPONSE_MAX_INPUT_BYTES {
        return Err(GeminiBufferedResponseError::InputTooLarge);
    }
    let capacity = input_bytes
        .checked_mul(6)
        .and_then(|value| value.checked_add(512))
        .ok_or(GeminiBufferedResponseError::Kernel(MojoError::InvalidInput))?;
    gemini_kernel_run(
        input,
        capacity,
        GEMINI_BUFFERED_RESPONSE_ABI_VERSION,
        prodex_mojo_gemini_buffered_response_kernel_v2,
    )
    .map_err(GeminiBufferedResponseError::Kernel)
}

type NativeResponseWriter =
    fn(&mut JsonOutput, GeminiResponseKernelInput<'_>) -> Result<(), MojoError>;

/// Runs one bounded Gemini response or stream JSON builder.
pub fn gemini_response_kernel(input: GeminiResponseKernelInput<'_>) -> Result<Vec<u8>, MojoError> {
    use GeminiResponseKernelOperation::*;

    let native: Option<NativeResponseWriter> = match input.operation {
        FinishReasonFailure => Some(status::write_failure),
        FinishReasonIncomplete => Some(status::write_incomplete),
        PromptFeedbackFailure => Some(status::write_prompt_feedback),
        RawFinishReason => Some(status::write_raw_finish_reason),
        RawResponseUsage => Some(payload::write_raw_usage),
        RawResponseMetadata => Some(payload::write_raw_metadata),
        StreamResponseId => Some(payload::write_stream_response_id),
        StreamModel => Some(payload::write_stream_model),
        StreamToolCallIds => Some(payload::write_tool_call_ids),
        StreamChunkMetadata => Some(payload::write_chunk_metadata),
        ConformancePreservesResponseIds => Some(envelope::write_conformance),
        NormalizeResponseEnvelope => Some(envelope::write_normalized),
        ResponseCreated | ResponseCompleted | ResponseIncomplete | ResponseMetadata => {
            Some(events::write_lifecycle)
        }
        OutputItemAdded | OutputItemDone => Some(events::write_item),
        FunctionCallArgumentsDelta => Some(events::write_call_arguments_delta),
        OutputTextDelta => Some(events::write_text_delta),
        ReasoningSummaryPartAdded | ReasoningSummaryTextDelta => Some(events::write_reasoning),
        StreamOutputTextItemId | StreamMediaItemId | StreamCitationItemId => {
            Some(stream_ids::write_uuid)
        }
        StreamFallbackResponseId | StreamFallbackToolCallId => Some(stream_ids::write_fallback_id),
        StreamShouldEmitArgumentsDelta => Some(stream_ids::write_arguments_delta_policy),
        _ => None,
    };
    if let Some(write) = native {
        let input_bytes = gemini_kernel_input_bytes(&input)?;
        let capacity = if input_bytes <= GEMINI_KERNEL_MAX_BYTES {
            input_bytes * 6 + 512
        } else if input_bytes <= GEMINI_RAW_RESPONSE_MAX_INPUT_BYTES {
            match input.operation {
                RawFinishReason | RawResponseUsage => 4 * 1024,
                RawResponseMetadata => input_bytes + 512,
                NormalizeResponseEnvelope => input_bytes + 64,
                _ => return Err(MojoError::InvalidInput),
            }
        } else {
            return Err(MojoError::InvalidInput);
        };
        if !matches!(input.total_token_count_present, 0 | 1) {
            return Err(super::issue(7, 1, 0, -1, 0, 1));
        }
        let mut output = JsonOutput::new(capacity);
        let result = write(&mut output, input);
        return output.finish(result);
    }
    ensure_rich_abi()?;
    let input_bytes = gemini_kernel_input_bytes(&input)?;
    if input_bytes > GEMINI_KERNEL_MAX_BYTES {
        return Err(MojoError::InvalidInput);
    }
    gemini_kernel_run(
        input,
        input_bytes * 6 + 512,
        RICH_ABI_VERSION,
        prodex_mojo_gemini_response_kernel_v1,
    )
}

/// Checks whether a normalized Gemini response keeps the response and tool-call IDs needed by
/// the translated fast path.
pub fn gemini_response_conformance_preserves_response_ids(raw: &str) -> Result<bool, MojoError> {
    let mut input = GeminiResponseKernelInput::new(
        GeminiResponseKernelOperation::ConformancePreservesResponseIds,
    );
    input.response = Some(raw);
    match gemini_response_kernel(input)?.as_slice() {
        b"true" => Ok(true),
        b"false" => Ok(false),
        _ => Err(MojoError::InvalidOutput),
    }
}

/// Normalizes a wrapped Gemini response envelope while preserving its raw fields.
pub fn gemini_response_normalize_response_envelope(raw: &str) -> Result<Vec<u8>, MojoError> {
    let mut input =
        GeminiResponseKernelInput::new(GeminiResponseKernelOperation::NormalizeResponseEnvelope);
    input.response = Some(raw);
    gemini_response_kernel(input)
}

#[cfg(all(test, feature = "mojo-rich"))]
#[path = "gemini_response_tests.rs"]
mod tests;

type GeminiKernelEntry = unsafe extern "C" fn(i64, u64, u64, i64, u64) -> i64;

fn gemini_kernel_run(
    input: GeminiResponseKernelInput<'_>,
    capacity: usize,
    abi_version: i64,
    entry: GeminiKernelEntry,
) -> Result<Vec<u8>, MojoError> {
    let mut output = vec![0_u8; capacity];
    let ffi_input = GeminiResponseKernelFfiInput {
        operation: gemini_kernel_operation(input.operation),
        sequence_number: input.sequence_number,
        created_at: input.created_at,
        summary_index: input.summary_index,
        prompt_token_count: input.prompt_token_count,
        candidate_token_count: input.candidate_token_count,
        total_token_count: input.total_token_count,
        total_token_count_present: input.total_token_count_present,
        cached_content_token_count: input.cached_content_token_count,
        thoughts_token_count: input.thoughts_token_count,
        tool_use_prompt_token_count: input.tool_use_prompt_token_count,
        response_id_present: i64::from(input.response_id.is_some()),
        call_id_present: i64::from(input.call_id.is_some()),
        model_present: i64::from(input.model.is_some()),
        usage_present: i64::from(input.usage.is_some()),
        metadata_present: i64::from(input.metadata.is_some()),
        signature_present: i64::from(input.signature.is_some()),
        namespace_present: i64::from(input.namespace.is_some()),
        response_id: gemini_kernel_view(input.response_id),
        call_id: gemini_kernel_view(input.call_id),
        name: gemini_kernel_view(input.name),
        delta: gemini_kernel_view(input.delta),
        reason: gemini_kernel_view(input.reason),
        message: gemini_kernel_view(input.message),
        item: gemini_kernel_view(input.item),
        metadata: gemini_kernel_view(input.metadata),
        response: gemini_kernel_view(input.response),
        content: gemini_kernel_view(input.content),
        output: gemini_kernel_view(input.output),
        model: gemini_kernel_view(input.model),
        usage: gemini_kernel_view(input.usage),
        signature: gemini_kernel_view(input.signature),
        namespace: gemini_kernel_view(input.namespace),
        arguments: gemini_kernel_view(input.arguments),
        created_at_present: i64::from(input.created_at_present),
        include_empty_usage: i64::from(input.include_empty_usage),
        include_empty_metadata: i64::from(input.include_empty_metadata),
        citations: gemini_kernel_view(input.citations),
        reason_present: i64::from(input.reason_present),
    };
    let mut written = 0_i64;
    let status = unsafe {
        entry(
            abi_version,
            mojo_pointer_address(&ffi_input),
            mojo_mut_pointer_address(output.as_mut_ptr()),
            i64::try_from(output.len()).map_err(|_| MojoError::InvalidInput)?,
            mojo_mut_pointer_address(&mut written),
        )
    };
    if status != 0 {
        return Err(match status {
            2 => MojoError::Structured(MojoIssue {
                domain: 7,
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
