use super::{
    MojoError, RICH_ABI_VERSION, RichStringView, ensure_rich_abi, mojo_mut_pointer_address,
    mojo_pointer_address,
};
use crate::json_scan::output::JsonOutput;

#[path = "anthropic_request/envelope.rs"]
mod envelope;
#[path = "anthropic_request/raw.rs"]
mod raw;
#[path = "anthropic_request/stream_event.rs"]
mod stream_event;
#[path = "anthropic_request/web_search.rs"]
mod web_search;

const ANTHROPIC_REQUEST_KERNEL_MAX_BYTES: usize = 4 * 1024 * 1024;

/// Deterministic JSON shapes emitted by the Anthropic request kernel.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnthropicRequestKernelOperation {
    RequestBody = 1,
    Message = 2,
    TextBlock = 3,
    ToolUseBlock = 4,
    ToolResultBlock = 5,
    ToolDeclaration = 6,
    ToolChoice = 7,
    WebSearchTool = 8,
    WebSearchCall = 9,
    ToolUseItem = 10,
    ToolUsage = 11,
    AppendMessage = 12,
    ResponseMessage = 13,
    ResponseReasoning = 14,
    StreamMessageStart = 20,
    StreamTextStart = 21,
    StreamToolStart = 22,
    StreamWebSearchStart = 23,
    StreamThinkingStart = 24,
    StreamTextDelta = 25,
    StreamArgumentsDelta = 26,
    StreamThinkingDelta = 27,
    StreamCompleted = 28,
    StreamError = 29,
    StreamEvent = 30,
    ResponseEnvelope = 31,
    WebSearchResult = 32,
    ResponseOutput = 33,
}

/// Inputs for one bounded Anthropic wire-shape operation.
#[derive(Debug, Clone, Copy)]
pub struct AnthropicRequestKernelInput<'a> {
    pub operation: AnthropicRequestKernelOperation,
    pub stream: bool,
    pub choice_kind: i64,
    pub created_at: u64,
    pub count: u64,
    pub index: Option<&'a str>,
    pub model: Option<&'a str>,
    pub system: Option<&'a str>,
    pub messages: Option<&'a str>,
    pub max_tokens: Option<&'a str>,
    pub temperature: Option<&'a str>,
    pub top_p: Option<&'a str>,
    pub stop_sequences: Option<&'a str>,
    pub tools: Option<&'a str>,
    pub tool_choice: Option<&'a str>,
    pub role: Option<&'a str>,
    pub blocks: Option<&'a str>,
    pub id: Option<&'a str>,
    pub name: Option<&'a str>,
    pub namespace: Option<&'a str>,
    pub input: Option<&'a str>,
    pub content: Option<&'a str>,
    pub arguments: Option<&'a str>,
    pub delta: Option<&'a str>,
    pub error: Option<&'a str>,
    pub queries: Option<&'a str>,
    pub allowed_domains: Option<&'a str>,
    pub blocked_domains: Option<&'a str>,
    pub user_location: Option<&'a str>,
    pub max_uses: Option<&'a str>,
    pub tool_use_id: Option<&'a str>,
}

impl<'a> AnthropicRequestKernelInput<'a> {
    pub const fn new(operation: AnthropicRequestKernelOperation) -> Self {
        Self {
            operation,
            stream: false,
            choice_kind: 0,
            created_at: 0,
            count: 0,
            index: None,
            model: None,
            system: None,
            messages: None,
            max_tokens: None,
            temperature: None,
            top_p: None,
            stop_sequences: None,
            tools: None,
            tool_choice: None,
            role: None,
            blocks: None,
            id: None,
            name: None,
            namespace: None,
            input: None,
            content: None,
            arguments: None,
            delta: None,
            error: None,
            queries: None,
            allowed_domains: None,
            blocked_domains: None,
            user_location: None,
            max_uses: None,
            tool_use_id: None,
        }
    }

    fn fragments_without_tool_input(self) -> impl Iterator<Item = &'a str> {
        [
            self.index,
            self.model,
            self.system,
            self.messages,
            self.max_tokens,
            self.temperature,
            self.top_p,
            self.stop_sequences,
            self.tools,
            self.tool_choice,
            self.role,
            self.blocks,
            self.id,
            self.name,
            self.namespace,
            self.content,
            self.arguments,
            self.delta,
            self.error,
            self.queries,
            self.allowed_domains,
            self.blocked_domains,
            self.user_location,
            self.max_uses,
            self.tool_use_id,
        ]
        .into_iter()
        .flatten()
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct AnthropicRequestKernelFfiInput {
    operation: i64,
    stream: i64,
    choice_kind: i64,
    created_at: u64,
    count: u64,
    index: RichStringView,
    model: RichStringView,
    system: RichStringView,
    messages: RichStringView,
    max_tokens: RichStringView,
    temperature: RichStringView,
    top_p: RichStringView,
    stop_sequences: RichStringView,
    tools: RichStringView,
    tool_choice: RichStringView,
    role: RichStringView,
    blocks: RichStringView,
    id: RichStringView,
    name: RichStringView,
    namespace: RichStringView,
    input: RichStringView,
    content: RichStringView,
    arguments: RichStringView,
    delta: RichStringView,
    error: RichStringView,
    queries: RichStringView,
    allowed_domains: RichStringView,
    blocked_domains: RichStringView,
    user_location: RichStringView,
    max_uses: RichStringView,
    tool_use_id: RichStringView,
}

const _: () = assert!(std::mem::size_of::<AnthropicRequestKernelFfiInput>() == 456);

unsafe extern "C" {
    fn prodex_mojo_rich_anthropic_request_kernel_v1(
        abi_version: i64,
        input: u64,
        output: u64,
        output_capacity: i64,
        written: u64,
    ) -> i64;
}

fn kernel_view(value: Option<&str>) -> RichStringView {
    value.map(super::view).unwrap_or_default()
}

type NativeWriter = fn(&mut JsonOutput, AnthropicRequestKernelInput<'_>) -> Result<(), MojoError>;

fn write_tool_use(
    output: &mut JsonOutput,
    input: AnthropicRequestKernelInput<'_>,
) -> Result<(), MojoError> {
    let (Some(id), Some(name), Some(arguments)) = (input.id, input.name, input.arguments) else {
        return Err(MojoError::InvalidInput);
    };
    if id.is_empty() || name.is_empty() || arguments.is_empty() {
        return Err(MojoError::InvalidInput);
    }
    output.append(br#"{"type":"function_call","call_id":"#)?;
    output.append(id.as_bytes())?;
    output.append(br#","name":"#)?;
    output.append(name.as_bytes())?;
    output.append(br#","arguments":"#)?;
    output.append(arguments.as_bytes())?;
    if let Some(namespace) = input.namespace.filter(|namespace| !namespace.is_empty()) {
        output.append(br#","namespace":"#)?;
        output.append(namespace.as_bytes())?;
    }
    output.append(b"}")
}

/// Runs one bounded Anthropic request, response, message, tool, web-search, or stream JSON writer.
pub fn anthropic_request_kernel(
    input: AnthropicRequestKernelInput<'_>,
) -> Result<Vec<u8>, MojoError> {
    use AnthropicRequestKernelOperation::{
        ResponseEnvelope, StreamEvent, ToolUseItem, WebSearchCall, WebSearchResult,
    };

    let native: Option<NativeWriter> = match input.operation {
        ResponseEnvelope => Some(envelope::write),
        StreamEvent => Some(stream_event::write),
        WebSearchCall => Some(web_search::write_call),
        WebSearchResult => Some(web_search::write_result),
        ToolUseItem => Some(write_tool_use),
        _ => None,
    };
    if native.is_none() {
        ensure_rich_abi()?;
    }
    let input_bytes = input
        .fragments_without_tool_input()
        .chain(input.input)
        .try_fold(0_usize, |total, value| total.checked_add(value.len()))
        .ok_or(MojoError::InvalidInput)?;
    if input_bytes > ANTHROPIC_REQUEST_KERNEL_MAX_BYTES {
        return Err(MojoError::InvalidInput);
    }
    let capacity = input_bytes
        .checked_mul(6)
        .and_then(|value| value.checked_add(4096))
        .ok_or(MojoError::InvalidInput)?;
    if let Some(write) = native {
        let partial_tool_input = input.operation == WebSearchCall && input.stream;
        if !(-1..=7).contains(&input.choice_kind)
            || !input.fragments_without_tool_input().all(raw::valid)
            || (!partial_tool_input && !input.input.is_none_or(raw::valid))
        {
            return Err(super::status_error(super::RICH_STATUS_UTF8, 9, 1, 0, 0));
        }
        let mut output = JsonOutput::new(capacity);
        let result = write(&mut output, input);
        return output.finish(result);
    }
    let ffi_input = AnthropicRequestKernelFfiInput {
        operation: input.operation as i64,
        stream: i64::from(input.stream),
        choice_kind: input.choice_kind,
        created_at: input.created_at,
        count: input.count,
        index: kernel_view(input.index),
        model: kernel_view(input.model),
        system: kernel_view(input.system),
        messages: kernel_view(input.messages),
        max_tokens: kernel_view(input.max_tokens),
        temperature: kernel_view(input.temperature),
        top_p: kernel_view(input.top_p),
        stop_sequences: kernel_view(input.stop_sequences),
        tools: kernel_view(input.tools),
        tool_choice: kernel_view(input.tool_choice),
        role: kernel_view(input.role),
        blocks: kernel_view(input.blocks),
        id: kernel_view(input.id),
        name: kernel_view(input.name),
        namespace: kernel_view(input.namespace),
        input: kernel_view(input.input),
        content: kernel_view(input.content),
        arguments: kernel_view(input.arguments),
        delta: kernel_view(input.delta),
        error: kernel_view(input.error),
        queries: kernel_view(input.queries),
        allowed_domains: kernel_view(input.allowed_domains),
        blocked_domains: kernel_view(input.blocked_domains),
        user_location: kernel_view(input.user_location),
        max_uses: kernel_view(input.max_uses),
        tool_use_id: kernel_view(input.tool_use_id),
    };
    let mut output = vec![0_u8; capacity];
    let mut written = 0_i64;
    let status = unsafe {
        prodex_mojo_rich_anthropic_request_kernel_v1(
            RICH_ABI_VERSION,
            mojo_pointer_address(&ffi_input),
            mojo_mut_pointer_address(output.as_mut_ptr()),
            i64::try_from(output.len()).map_err(|_| MojoError::InvalidInput)?,
            mojo_mut_pointer_address(&mut written),
        )
    };
    if status != 0 {
        return Err(super::status_error(status, 9, 1, 0, 0));
    }
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > output.len() {
        return Err(MojoError::InvalidOutput);
    }
    output.truncate(written);
    Ok(output)
}
