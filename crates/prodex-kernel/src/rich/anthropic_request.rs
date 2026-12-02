use crate::KernelError;
use crate::json_scan::output::JsonOutput;

#[path = "anthropic_request/envelope.rs"]
mod envelope;
#[path = "anthropic_request/raw.rs"]
mod raw;
#[path = "anthropic_request/response_output.rs"]
mod response_output;
#[path = "anthropic_request/stream_event.rs"]
mod stream_event;
#[path = "anthropic_request/web_search.rs"]
mod web_search;

const ANTHROPIC_REQUEST_KERNEL_MAX_BYTES: usize = 4 * 1024 * 1024;

/// Deterministic JSON shapes emitted by the Anthropic request kernel.
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnthropicRequestKernelOperation {
    WebSearchCall = 9,
    ToolUseItem = 10,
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

fn write_tool_use(
    output: &mut JsonOutput,
    input: AnthropicRequestKernelInput<'_>,
) -> Result<(), KernelError> {
    let (Some(id), Some(name), Some(arguments)) = (input.id, input.name, input.arguments) else {
        return Err(KernelError::InvalidInput);
    };
    if id.is_empty() || name.is_empty() || arguments.is_empty() {
        return Err(KernelError::InvalidInput);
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

/// Writes a bounded Anthropic response, tool, web-search, or stream shape.
pub fn anthropic_request_kernel(
    input: AnthropicRequestKernelInput<'_>,
) -> Result<Vec<u8>, KernelError> {
    use AnthropicRequestKernelOperation::*;

    let input_bytes = input
        .fragments_without_tool_input()
        .chain(input.input)
        .try_fold(0_usize, |total, value| total.checked_add(value.len()))
        .ok_or(KernelError::InvalidInput)?;
    if input_bytes > ANTHROPIC_REQUEST_KERNEL_MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let partial_tool_input = input.operation == WebSearchCall && input.stream;
    if !(-1..=7).contains(&input.choice_kind)
        || !input.fragments_without_tool_input().all(raw::valid)
        || (!partial_tool_input && !input.input.is_none_or(raw::valid))
    {
        return Err(super::issue(9, 1, 0, -1, 0, 0));
    }
    let capacity = input_bytes * 6 + 4096;
    let mut output = JsonOutput::new(capacity);
    let result = match input.operation {
        ResponseEnvelope => envelope::write(&mut output, input),
        ResponseOutput => response_output::write(&mut output, input),
        StreamEvent => stream_event::write(&mut output, input),
        ToolUseItem => write_tool_use(&mut output, input),
        WebSearchCall => web_search::write_call(&mut output, input),
        WebSearchResult => web_search::write_result(&mut output, input),
    };
    output.finish(result)
}
