#[path = "kiro/anthropic_response.rs"]
mod anthropic_response;
pub use anthropic_response::{kiro_anthropic_sse_body, kiro_rewrite_anthropic_response_json};

#[path = "kiro/chat_response.rs"]
mod chat_response;
pub use chat_response::{kiro_chat_response_input_plan, kiro_rewrite_chat_response_json};

#[path = "kiro/anthropic_request.rs"]
mod anthropic_request;
#[path = "kiro/chat_items.rs"]
mod chat_items;
#[path = "kiro/chat_request.rs"]
mod chat_request;
pub use chat_request::kiro_rewrite_chat_request_json;
#[path = "kiro/prompt.rs"]
mod prompt;
use crate::{KernelError, json_scan::output::JsonOutput};
mod validation;
pub use validation::kiro_validate_request_json;

/// Deterministic Kiro request, response, and stream JSON shapes.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KiroKernelOperation {
    RequestBody = 1,
    LegacyFunctionTool = 6,
    LegacyToolChoice = 7,
    AnthropicRequestRewrite = 49,
    RawResponsesItemsFromChatMessage = 51,
    PromptFromChatMessages = 53,
}

/// Inputs for one bounded Kiro JSON or text transformation.
#[derive(Debug, Clone, Copy)]
pub struct KiroKernelInput<'a> {
    pub operation: KiroKernelOperation,
    pub model: Option<&'a str>,
    pub input: Option<&'a str>,
    pub extra: Option<&'a str>,
}

/// Outcome of the coarse Kiro chat-compat request rewrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KiroChatRewriteIssue {
    None,
    MissingMessages,
    InvalidMessages,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KiroChatRewrite {
    pub body: Vec<u8>,
    pub issue: KiroChatRewriteIssue,
}

/// Selects the Kiro request surface whose capability rules are being checked.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KiroRequestValidationMode {
    ChatCompletions = 1,
    Responses = 2,
}

/// First unsupported capability in a Kiro request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KiroRequestValidationPlan {
    pub reason: i64,
    pub detail: i64,
    pub detail_is_invalid: bool,
}

impl KiroRequestValidationPlan {
    pub const REASON_NONE: i64 = 0;
    pub const REASON_CHAT_RESPONSE_FORMAT: i64 = 1;
    pub const REASON_CHAT_CHOICE_COUNT: i64 = 2;
    pub const REASON_CHAT_STOP: i64 = 3;
    pub const REASON_CHAT_TEMPERATURE: i64 = 4;
    pub const REASON_CHAT_TOP_P: i64 = 5;
    pub const REASON_CHAT_PRESENCE_PENALTY: i64 = 6;
    pub const REASON_CHAT_FREQUENCY_PENALTY: i64 = 7;
    pub const REASON_CHAT_SEED: i64 = 8;
    pub const REASON_CHAT_PARALLEL_TOOL_CALLS: i64 = 9;
    pub const REASON_TOKEN_LIMIT: i64 = 10;
    pub const REASON_GENERATION_CONTROL: i64 = 11;
    pub const REASON_RESPONSE_STOP: i64 = 12;
    pub const REASON_LOGPROBS: i64 = 13;
    pub const REASON_TOP_LOGPROBS: i64 = 14;
    pub const REASON_RESPONSE_FORMAT: i64 = 15;
    pub const REASON_TOOL_CHOICE: i64 = 16;
    pub const REASON_TOOLS: i64 = 17;
    pub const REASON_WEB_SEARCH: i64 = 18;
    pub const REASON_REASONING_EFFORT: i64 = 19;
}

impl<'a> KiroKernelInput<'a> {
    pub const fn new(operation: KiroKernelOperation) -> Self {
        Self {
            operation,
            model: None,
            input: None,
            extra: None,
        }
    }
}

const KIRO_KERNEL_MAX_BYTES: usize = 4 * 1024 * 1024;

type RawRequestWriter = fn(&str, usize) -> Result<Vec<u8>, KernelError>;
/// Maximum canonical JSON response size accepted by Kiro response transforms.
pub const KIRO_RESPONSE_MAX_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KiroChatResponseInputPlan {
    Valid,
    TooLarge,
    InvalidJson,
    InvalidResponseBody,
}
const KIRO_RESPONSE_MAX_OUTPUT_BYTES: usize = 256 * 1024 * 1024;

/// Runs one bounded Kiro request or text transformation.
pub fn kiro_kernel(input: KiroKernelInput<'_>) -> Result<Vec<u8>, KernelError> {
    let input_bytes = [input.model, input.input, input.extra]
        .into_iter()
        .flatten()
        .try_fold(0_usize, |total, value| total.checked_add(value.len()))
        .filter(|bytes| *bytes <= KIRO_KERNEL_MAX_BYTES)
        .ok_or(KernelError::InvalidInput)?;
    let capacity = input_bytes * 8 + 4096;
    let writer: RawRequestWriter = match input.operation {
        KiroKernelOperation::RequestBody => return write_request(input, capacity),
        KiroKernelOperation::PromptFromChatMessages => prompt::from_chat_messages,
        KiroKernelOperation::LegacyFunctionTool => chat_items::legacy_function,
        KiroKernelOperation::LegacyToolChoice => chat_items::legacy_choice,
        KiroKernelOperation::AnthropicRequestRewrite => anthropic_request::rewrite,
        KiroKernelOperation::RawResponsesItemsFromChatMessage => chat_items::chat_message_items,
    };
    writer(input.input.ok_or(KernelError::InvalidInput)?, capacity)
}

fn write_request(input: KiroKernelInput<'_>, capacity: usize) -> Result<Vec<u8>, KernelError> {
    let mut output = JsonOutput::new(capacity);
    output.append(b"{")?;
    let start = output.position();
    if let Some(model) = input.model {
        output.append(br#""model":"#)?;
        output.quoted(model)?;
    }
    if let Some(items) = input.input {
        if crate::json_scan::root_value_span(items.as_bytes()).is_none() {
            return Err(KernelError::InvalidInput);
        }
        output.separator(start)?;
        output.append(br#""input":"#)?;
        output.append(items.as_bytes())?;
    }
    if let Some(extra) = input.extra {
        let fields = extra
            .strip_prefix('{')
            .and_then(|text| text.strip_suffix('}'))
            .ok_or(KernelError::InvalidInput)?;
        for field in crate::json_scan::raw::object_members(extra, 0)? {
            field?;
        }
        if !fields.trim().is_empty() {
            output.separator(start)?;
            output.append(fields.as_bytes())?;
        }
    }
    output.append(b"}")?;
    output.finish(Ok(()))
}

/// Removes external tool controls from one canonical Kiro request object.
pub fn kiro_strip_external_tool_controls_json(
    input: &str,
    sub_agent: bool,
) -> Result<Vec<u8>, KernelError> {
    use crate::json_scan::{raw, root_value_span};

    if input.len() > KIRO_KERNEL_MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let span = root_value_span(input.as_bytes()).ok_or(KernelError::InvalidInput)?;
    let fields = raw::object_members(&input[span], 0)?;
    let mut output = Vec::with_capacity(input.len());
    output.push(b'{');
    for field in fields {
        let (key, value) = field?;
        let name = raw::string_body(key);
        if matches!(name, Some("tools" | "functions"))
            || sub_agent
                && matches!(
                    name,
                    Some(
                        "parallel_tool_calls"
                            | "tool_choice"
                            | "function_call"
                            | "web_search_options"
                    )
                )
        {
            continue;
        }
        if output.len() > 1 {
            output.push(b',');
        }
        output.extend_from_slice(key.as_bytes());
        output.push(b':');
        output.extend_from_slice(value.as_bytes());
    }
    output.push(b'}');
    Ok(output)
}
