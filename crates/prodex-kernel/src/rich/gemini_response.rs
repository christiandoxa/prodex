use crate::KernelError;
use crate::json_scan::output::JsonOutput;

#[path = "gemini_chat_assistant.rs"]
mod chat_assistant;
#[path = "gemini_response/containers.rs"]
mod containers;
#[path = "gemini_response/envelope.rs"]
mod envelope;
#[path = "gemini_response/events.rs"]
mod events;
#[path = "gemini_response/payload.rs"]
mod payload;
#[path = "gemini_response/raw_stream.rs"]
mod raw_stream;
#[path = "gemini_response/shapes.rs"]
mod shapes;
#[path = "gemini_response/status.rs"]
mod status;
#[path = "gemini_response/stream_ids.rs"]
mod stream_ids;
#[path = "gemini_response/tool_calls.rs"]
mod tool_calls;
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
    ChatFunctionCallItem = 21,
    BufferedResponse = 26,
    StreamAssistantMessage = 29,
    StreamOutputItems = 30,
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

/// Input limit for the buffered-response writer.
pub const GEMINI_BUFFERED_RESPONSE_MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;
const GEMINI_RAW_RESPONSE_MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;

const GEMINI_KERNEL_MAX_BYTES: usize = 4 * 1024 * 1024;

fn gemini_kernel_input_bytes(input: &GeminiResponseKernelInput<'_>) -> Result<usize, KernelError> {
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
            .ok_or(KernelError::InvalidInput)
    })
}

/// Buffered-response kernel errors, including its explicit size ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeminiBufferedResponseError {
    InputTooLarge,
    Kernel(KernelError),
}

/// Assembles a bounded buffered Gemini response.
pub fn gemini_buffered_response_kernel(
    input: GeminiResponseKernelInput<'_>,
) -> Result<Vec<u8>, GeminiBufferedResponseError> {
    if input.operation != GeminiResponseKernelOperation::BufferedResponse {
        return Err(GeminiBufferedResponseError::Kernel(
            KernelError::InvalidInput,
        ));
    }
    let input_bytes =
        gemini_kernel_input_bytes(&input).map_err(GeminiBufferedResponseError::Kernel)?;
    if input_bytes > GEMINI_BUFFERED_RESPONSE_MAX_INPUT_BYTES {
        return Err(GeminiBufferedResponseError::InputTooLarge);
    }
    run_native_response(input, input_bytes * 6 + 512, containers::write_buffered)
        .map_err(GeminiBufferedResponseError::Kernel)
}

type NativeResponseWriter =
    fn(&mut JsonOutput, GeminiResponseKernelInput<'_>) -> Result<(), KernelError>;

fn run_native_response(
    input: GeminiResponseKernelInput<'_>,
    capacity: usize,
    write: NativeResponseWriter,
) -> Result<Vec<u8>, KernelError> {
    let invalid_buffered_flags = input.operation == GeminiResponseKernelOperation::BufferedResponse
        && input
            .response
            .is_some_and(|flags| flags.bytes().any(|flag| !matches!(flag, b'0' | b'1')));
    if !matches!(input.total_token_count_present, 0 | 1) || invalid_buffered_flags {
        return Err(super::issue(7, 1, 0, -1, 0, 1));
    }
    let mut output = JsonOutput::new(capacity);
    let result = write(&mut output, input);
    output.finish(result)
}

/// Runs one bounded Gemini response or stream JSON builder.
pub fn gemini_response_kernel(
    input: GeminiResponseKernelInput<'_>,
) -> Result<Vec<u8>, KernelError> {
    use GeminiResponseKernelOperation::*;

    let write: NativeResponseWriter = match input.operation {
        FinishReasonFailure => status::write_failure,
        FinishReasonIncomplete => status::write_incomplete,
        PromptFeedbackFailure => status::write_prompt_feedback,
        RawFinishReason => status::write_raw_finish_reason,
        RawResponseUsage => payload::write_raw_usage,
        RawResponseMetadata => payload::write_raw_metadata,
        StreamResponseId => payload::write_stream_response_id,
        StreamModel => payload::write_stream_model,
        StreamToolCallIds => payload::write_tool_call_ids,
        StreamChunkMetadata => payload::write_chunk_metadata,
        ConformancePreservesResponseIds => envelope::write_conformance,
        NormalizeResponseEnvelope => envelope::write_normalized,
        ResponseCreated | ResponseCompleted | ResponseIncomplete | ResponseMetadata => {
            events::write_lifecycle
        }
        OutputItemAdded | OutputItemDone => events::write_item,
        FunctionCallArgumentsDelta => events::write_call_arguments_delta,
        OutputTextDelta => events::write_text_delta,
        ReasoningSummaryPartAdded | ReasoningSummaryTextDelta => events::write_reasoning,
        StreamOutputTextItemId | StreamMediaItemId | StreamCitationItemId => stream_ids::write_uuid,
        StreamFallbackResponseId | StreamFallbackToolCallId => stream_ids::write_fallback_id,
        StreamShouldEmitArgumentsDelta => stream_ids::write_arguments_delta_policy,
        TextSource | ReasoningSource => shapes::write_text_source,
        FunctionCallSource => shapes::write_function_source,
        OutputTextContent => shapes::write_output_text,
        MessageItem | OutputMessageItem => shapes::write_message_item,
        ResponseValue => shapes::write_response_value,
        BufferedResponse => containers::write_buffered,
        StreamAssistantMessage => containers::write_stream_assistant,
        StreamOutputItems => containers::write_stream_output_items,
        StreamAddedToolCallItem => tool_calls::write_added,
        StreamCompletedToolCallItem => tool_calls::write_completed,
        ChatFunctionCallItem => tool_calls::write_chat_call,
        StreamToolCall => tool_calls::write_stream_call,
        StreamFunctionCallDelta => tool_calls::write_function_delta,
        StreamEventTransform => raw_stream::write_transform,
        FunctionCallArgumentsDeltaWithThoughtSignature => raw_stream::write_signature,
    };
    let input_bytes = gemini_kernel_input_bytes(&input)?;
    let capacity = if input_bytes <= GEMINI_KERNEL_MAX_BYTES {
        input_bytes * 6 + 512
    } else if input_bytes <= GEMINI_RAW_RESPONSE_MAX_INPUT_BYTES {
        match input.operation {
            RawFinishReason | RawResponseUsage => 4 * 1024,
            RawResponseMetadata => input_bytes + 512,
            NormalizeResponseEnvelope => input_bytes + 64,
            _ => return Err(KernelError::InvalidInput),
        }
    } else {
        return Err(KernelError::InvalidInput);
    };
    run_native_response(input, capacity, write)
}

/// Checks whether a normalized Gemini response keeps the response and tool-call IDs needed by
/// the translated fast path.
pub fn gemini_response_conformance_preserves_response_ids(raw: &str) -> Result<bool, KernelError> {
    let mut input = GeminiResponseKernelInput::new(
        GeminiResponseKernelOperation::ConformancePreservesResponseIds,
    );
    input.response = Some(raw);
    match gemini_response_kernel(input)?.as_slice() {
        b"true" => Ok(true),
        b"false" => Ok(false),
        _ => Err(KernelError::InvalidOutput),
    }
}

/// Normalizes a wrapped Gemini response envelope while preserving its raw fields.
pub fn gemini_response_normalize_response_envelope(raw: &str) -> Result<Vec<u8>, KernelError> {
    let mut input =
        GeminiResponseKernelInput::new(GeminiResponseKernelOperation::NormalizeResponseEnvelope);
    input.response = Some(raw);
    gemini_response_kernel(input)
}

#[cfg(test)]
#[path = "gemini_response_tests.rs"]
mod tests;
