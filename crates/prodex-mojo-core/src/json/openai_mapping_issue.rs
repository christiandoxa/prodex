//! Diagnostics shared by the parsed and typed Chat compatibility interfaces.

use crate::MojoError;

pub(crate) fn diagnostic(provider: &str, issue: &str) -> Result<String, MojoError> {
    let length = provider
        .len()
        .checked_add(issue.len())
        .ok_or(MojoError::Capacity)?;
    let mut message = String::new();
    message
        .try_reserve_exact(length)
        .map_err(|_| MojoError::Capacity)?;
    message.push_str(provider);
    message.push_str(issue);
    Ok(message)
}

#[derive(Clone, Copy)]
pub(crate) enum MappingIssue {
    Messages,
    ResponseFormat,
    Reasoning,
    PreviousResponse,
    TextFormat,
    MultipleChoices,
    Metadata,
    SafetyIdentifier,
    WebSearchOptions,
    NonFunctionTools,
    ToolChoice,
    ParallelToolsDisabled,
    Logprobs,
    StopSequences,
    InputCustomTool,
    InputNonText,
}

impl MappingIssue {
    const fn parameter(self) -> (&'static str, &'static str) {
        match self {
            Self::Messages => (
                "messages",
                " Responses chat-compat expects Responses input, not raw chat-completions messages",
            ),
            Self::ResponseFormat => (
                "response_format.type",
                " Responses chat-compat does not translate response_format controls",
            ),
            Self::Reasoning => (
                "reasoning",
                " Responses chat-compat does not map Responses reasoning controls",
            ),
            Self::PreviousResponse => (
                "previous_response_id",
                " Responses chat-compat does not map previous_response_id continuation state",
            ),
            Self::TextFormat => (
                "text.format",
                " Responses chat-compat does not translate text.format controls",
            ),
            Self::MultipleChoices => (
                "n>1",
                " Responses chat-compat returns only the first choice and does not support n>1",
            ),
            Self::Metadata => (
                "metadata",
                " Responses chat-compat does not translate request metadata",
            ),
            Self::SafetyIdentifier => (
                "safety_identifier",
                " Responses chat-compat does not translate safety_identifier",
            ),
            Self::WebSearchOptions => (
                "web_search_options",
                " Responses chat-compat does not translate web_search_options",
            ),
            Self::NonFunctionTools => (
                "tools[type!=function]",
                " Responses chat-compat only forwards function tools",
            ),
            Self::ToolChoice => (
                "tool_choice[type!=function]",
                " Responses chat-compat only forwards function tool_choice controls",
            ),
            Self::ParallelToolsDisabled => (
                "parallel_tool_calls=false",
                " Responses chat-compat does not prove a compatible parallel_tool_calls=false control",
            ),
            Self::Logprobs => (
                "logprobs/top_logprobs",
                " Responses chat-compat does not translate logprobs controls",
            ),
            Self::StopSequences => (
                "stop_sequences",
                " Responses chat-compat does not translate stop_sequences",
            ),
            Self::InputCustomTool => (
                "input[type=custom_tool_call|tool_search_call]",
                " Responses chat-compat only translates message/function-call history items",
            ),
            Self::InputNonText => (
                "input[*].content[type!=text]",
                " Responses chat-compat currently translates only text input content",
            ),
        }
    }

    pub(crate) const fn reason(self) -> &'static str {
        self.parameter().1
    }
}

#[cfg(feature = "mojo-rich")]
pub(crate) const GENERIC_PARAMETERS: [(&str, &str); 16] = [
    MappingIssue::InputNonText.parameter(),
    MappingIssue::ResponseFormat.parameter(),
    MappingIssue::Reasoning.parameter(),
    MappingIssue::TextFormat.parameter(),
    MappingIssue::MultipleChoices.parameter(),
    MappingIssue::Metadata.parameter(),
    MappingIssue::SafetyIdentifier.parameter(),
    MappingIssue::WebSearchOptions.parameter(),
    MappingIssue::InputCustomTool.parameter(),
    MappingIssue::Messages.parameter(),
    MappingIssue::NonFunctionTools.parameter(),
    MappingIssue::ToolChoice.parameter(),
    MappingIssue::ParallelToolsDisabled.parameter(),
    MappingIssue::Logprobs.parameter(),
    MappingIssue::StopSequences.parameter(),
    MappingIssue::PreviousResponse.parameter(),
];
