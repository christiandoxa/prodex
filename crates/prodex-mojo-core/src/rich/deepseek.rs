#[path = "deepseek/bridge_item.rs"]
mod bridge_item;
#[path = "deepseek/bridge_tools.rs"]
mod bridge_tools;
#[path = "deepseek/common_request.rs"]
mod common_request;
#[path = "deepseek/content.rs"]
mod content;
#[path = "deepseek/events.rs"]
mod events;
#[path = "deepseek/history.rs"]
mod history;
#[path = "deepseek/validation.rs"]
mod validation;
pub use super::deepseek_request_diagnostic::deepseek_request_issue_message;
#[path = "deepseek/input_item_issue.rs"]
mod input_item_issue;
pub use input_item_issue::deepseek_input_item_issue_message;
#[path = "deepseek/raw_projection.rs"]
mod raw_projection;
#[path = "deepseek/request.rs"]
mod request;
#[path = "deepseek/request_policy.rs"]
mod request_policy;
pub use request_policy::{
    DeepSeekRequestPolicyOperation, DeepSeekRequestPolicyPlan, deepseek_request_policy,
};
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

use super::MojoError;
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

unsafe extern "C" {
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
    // The aggregate limit already covers the operation's widened views.
    match input.operation {
        DeepSeekKernelOperation::BufferedResponse => input.output = None,
        DeepSeekKernelOperation::BufferedOutputTextItem => input.delta = None,
        DeepSeekKernelOperation::ResponseToolCallItem => input.arguments = None,
        DeepSeekKernelOperation::ResponseMetadata
        | DeepSeekKernelOperation::ChatAssistantMessages => input.response = None,
        DeepSeekKernelOperation::ResponsesHistoryCallId
        | DeepSeekKernelOperation::ResponsesContentText => input.input = None,
        DeepSeekKernelOperation::ResponsesHistorySummary => input.call_id = None,
        DeepSeekKernelOperation::ResponsesHistoryContainsCallId => {
            input.messages = None;
            input.call_id = None;
        }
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

type KernelWriter = fn(&mut JsonOutput, DeepSeekKernelInput<'_>) -> Result<(), MojoError>;

/// Runs one bounded DeepSeek request, response, or stream JSON builder.
pub fn deepseek_kernel(input: DeepSeekKernelInput<'_>) -> Result<Vec<u8>, MojoError> {
    use DeepSeekKernelOperation::*;

    let input_bytes = input_bytes(&input)?;
    if input_bytes > kernel_input_limit(input.operation) {
        return Err(MojoError::InvalidInput);
    }
    let capacity = kernel_output_capacity(input.operation, input_bytes)?;
    let write: KernelWriter = match input.operation {
        StreamToolCallDelta => stream_projection::write_tool_call_delta,
        StreamChunkMetadata => stream_projection::write_chunk_metadata,
        StreamChoiceMetadata => stream_projection::write_choice_metadata,
        StreamChoiceDelta => stream_projection::write_choice_delta,
        StreamResponseMetadata => stream_projection::write_response_metadata,
        StreamErrorClassification => stream_projection::write_error,
        ResponseCreatedEvent => events::write_created,
        ResponseCompletedEvent => events::write_completed,
        OutputItemAddedEvent | OutputItemDoneEvent => events::write_output_item,
        FunctionCallArgumentsDeltaEvent => events::write_call_delta,
        OutputTextDeltaEvent => events::write_text_delta,
        FunctionCallArgumentsDeltaSource | TextDeltaSource => events::write_delta_source,
        BufferedResponse => response::write_buffered_response,
        StreamResponseValue => response::write_stream_response,
        StreamAssistantMessage => response::write_chat_assistant,
        BufferedOutputTextItem | OutputTextItem => response::write_output_text,
        FunctionCallItem | AddedFunctionCallItem | ToolSearchItem | CustomToolCallItem => {
            tool_items::write_stream_item
        }
        ResponseToolCallItem => tool_items::write_response_item,
        SystemMessage | UserMessage => request::write_prompt_message,
        PrimitiveRequestFields => request::write_primitive_fields,
        ReasoningParameters => request::write_reasoning_parameters,
        ResponseFormat => request::write_response_format,
        UserId => request::write_user_id,
        RequestMetadata => request::write_request_metadata,
        ChatRole => request::write_chat_role,
        ResponsesHistoryCallId => history::write_history_call_id,
        ResponsesHistoryContainsCallId => history::write_history_contains_call_id,
        StandaloneContextOutput => history::write_standalone_context,
        ResponsesHistorySummary => history::write_history_summary,
        ResponsesContentText => content::write_responses_content_text,
        ChatAssistantMessages => content::write_chat_assistant_messages,
        InputItemValidation => validation::write_input_item_validation,
        RawBridgeInputItem => bridge_item::write_bridge_item,
        ResponseMetadata => response::write_response_metadata,
        ResponseUsage => response::write_response_usage,
        RawCommonRequest => common_request::write_common_request,
        StrictFunctionSchema => {
            return crate::deepseek_strict_schema::normalize_standalone(
                input.input.unwrap_or_default(),
                capacity,
            );
        }
    };
    if input_bytes > DEEPSEEK_KERNEL_MAX_BYTES {
        validate_native_view_limits(input)?;
    }
    let mut output = JsonOutput::new(capacity);
    let result = write(&mut output, input);
    output.finish(result)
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
    fn deepseek_issue_message_rejects_unknown_tags() {
        for tag in [i64::MIN, -1, 0, 22, i64::MAX] {
            assert_eq!(
                deepseek_request_issue_message(tag, "unknown"),
                Err(MojoError::InvalidInput),
            );
        }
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
