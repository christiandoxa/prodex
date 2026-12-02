use super::KernelError;

#[path = "openai_compat/request.rs"]
mod request;
#[path = "openai_compat/response.rs"]
mod response;
#[path = "openai_compat/values.rs"]
mod values;

pub use request::{
    openai_compat_request_message, openai_compat_supported_params, openai_compat_validate_request,
};
pub use response::{openai_compat_rtk_arguments, openai_compat_stream_event};
pub use values::{
    openai_compat_output_text, openai_compat_response_usage, openai_compat_split_tool_name,
};

const OPENAI_COMPAT_KERNEL_MAX_BYTES: usize = 4 * 1024 * 1024;

/// Deterministic operation implemented by the OpenAI chat-compatibility kernel.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenAiCompatKernelOperation {
    ValidateRequest = 1,
    ParameterSupport = 2,
    RequestMessage = 3,
    OutputText = 4,
    ResponseUsage = 5,
    SplitToolName = 6,
    RtkArguments = 7,
    StreamEvent = 8,
    Response = 9,
    StreamEventFromChat = 10,
}

/// Message shape requested from the chat-compatibility kernel.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenAiCompatMessageKind {
    System = 1,
    User = 2,
    Role = 3,
    FunctionCall = 4,
    FunctionCallOutput = 5,
}

/// Stream event shape requested from the chat-compatibility kernel.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenAiCompatStreamKind {
    Done = 1,
    TextDelta = 2,
    FunctionCallArgumentsDelta = 3,
}

/// Request facts used for compatibility validation.
#[derive(Debug, Clone, Copy)]
pub struct OpenAiCompatValidationInput {
    pub provider: &'static str,
    pub has_messages: bool,
    pub has_response_format: bool,
    pub has_reasoning: bool,
    pub has_previous_response_id: bool,
    pub has_text_format: bool,
    pub n_gt_one: bool,
    pub has_metadata: bool,
    pub has_safety_identifier: bool,
    pub has_web_search_options: bool,
    pub tools_non_function: bool,
    pub tool_choice_invalid: bool,
    pub parallel_tool_calls_false: bool,
    pub has_logprobs: bool,
    pub has_top_logprobs: bool,
    pub has_stop_sequences: bool,
    pub input_custom_tool: bool,
    pub input_non_text: bool,
}

/// Fields used to build a Chat Completions message.
#[derive(Debug, Clone, Copy)]
pub struct OpenAiCompatMessageInput<'a> {
    pub kind: OpenAiCompatMessageKind,
    pub role: Option<&'a str>,
    pub text: Option<&'a str>,
    pub call_id: Option<&'a str>,
    pub namespace: Option<&'a str>,
    pub name: Option<&'a str>,
    pub arguments: Option<&'a str>,
}

/// Fields used to build a Responses SSE event.
#[derive(Debug, Clone, Copy)]
pub struct OpenAiCompatStreamInput<'a> {
    pub kind: OpenAiCompatStreamKind,
    pub call_id: Option<&'a str>,
    pub name: Option<&'a str>,
    pub delta: Option<&'a str>,
}

/// One unsupported Responses parameter and its explanation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenAiCompatParameter {
    pub field: String,
    pub reason: String,
}

/// Error returned by a bounded OpenAI compatibility kernel call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenAiCompatError {
    Kernel(KernelError),
    Rejected(String),
}

impl From<KernelError> for OpenAiCompatError {
    fn from(error: KernelError) -> Self {
        Self::Kernel(error)
    }
}

fn bounded_input_size<const N: usize>(
    parts: [Option<&str>; N],
) -> Result<usize, OpenAiCompatError> {
    let size = parts
        .into_iter()
        .flatten()
        .try_fold(0_usize, |total, part| total.checked_add(part.len()))
        .ok_or(KernelError::InvalidInput)?;
    if size > OPENAI_COMPAT_KERNEL_MAX_BYTES {
        return Err(KernelError::InvalidInput.into());
    }
    Ok(size)
}

/// Strict chat-completions SSE envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenAiCompatSseEnvelope<'a> {
    Unsupported,
    Done,
    Json(&'a str),
}

/// Recognize the frame and return the original payload for the JSON decoder.
pub fn openai_compat_sse_envelope(event: &str) -> Result<OpenAiCompatSseEnvelope<'_>, KernelError> {
    let payload = event
        .strip_prefix("data: ")
        .and_then(|frame| frame.strip_suffix("\n\n"));
    Ok(match payload {
        None => OpenAiCompatSseEnvelope::Unsupported,
        Some("[DONE]") => OpenAiCompatSseEnvelope::Done,
        Some(payload) => OpenAiCompatSseEnvelope::Json(payload),
    })
}

#[cfg(test)]
mod sse_envelope_tests {
    use super::*;

    #[test]
    fn chat_compat_sse_envelope_preserves_exact_framing_and_done() {
        use OpenAiCompatSseEnvelope::{Done, Json, Unsupported};
        for (source, expected) in [
            ("data: [DONE]\n\n", Done),
            ("data: {}\n\n", Json("{}")),
            ("data: \n\n", Json("")),
            ("data:  \n\n", Json(" ")),
            ("data: 雪\n\n", Json("雪")),
            (
                "data: {\"text\":\"a\\nb\"}\n\n",
                Json("{\"text\":\"a\\nb\"}"),
            ),
            ("", Unsupported),
            ("DATA: [DONE]\n\n", Unsupported),
            ("data:[DONE]\n\n", Unsupported),
            ("data: [DONE]\r\n\r\n", Unsupported),
            ("data: [DONE]\n", Unsupported),
            ("event: begin\ndata: [DONE]\n\n", Unsupported),
            ("data: [DONE]\n\n\n", Json("[DONE]\n")),
            ("data: [done]\n\n", Json("[done]")),
        ] {
            assert_eq!(
                openai_compat_sse_envelope(source),
                Ok(expected),
                "{source:?}"
            );
        }
    }
}
