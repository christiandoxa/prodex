//! Kiro supported-parameter reporting.

use crate::translator::{ProviderParamSupport, ProviderUnsupportedReason};

fn support(unsupported: &[(&str, &str)]) -> ProviderParamSupport {
    ProviderParamSupport {
        supported: true,
        unsupported: unsupported
            .iter()
            .map(|&(field, reason)| ProviderUnsupportedReason {
                field: field.to_owned(),
                reason: reason.to_owned(),
            })
            .collect(),
    }
}

pub(super) fn kiro_chat_completions_supported_params() -> ProviderParamSupport {
    support(&[
        (
            "response_format(json_schema/json_object)",
            "Kiro currently supports only text chat response_format",
        ),
        (
            "n>1",
            "Kiro currently supports only one chat completion choice",
        ),
        (
            "stop",
            "Kiro does not currently support non-empty chat stop sequences",
        ),
        (
            "temperature",
            "Kiro does not currently support non-default chat temperature",
        ),
        (
            "top_p",
            "Kiro does not currently support non-default chat top_p",
        ),
        (
            "presence_penalty",
            "Kiro does not currently support non-default chat presence_penalty",
        ),
        (
            "frequency_penalty",
            "Kiro does not currently support non-default chat frequency_penalty",
        ),
        ("seed", "Kiro does not currently support chat seed"),
        (
            "parallel_tool_calls",
            "Kiro does not currently support chat parallel_tool_calls=false",
        ),
        ("user", "Kiro ignores chat user metadata"),
        (
            "max_output_tokens/max_tokens/max_completion_tokens",
            "Kiro ACP does not expose chat token-limit controls",
        ),
        (
            "tool_choice!=auto/function_call",
            "Kiro ACP owns tool selection",
        ),
        (
            "logprobs/top_logprobs",
            "Kiro ACP does not expose log probabilities",
        ),
    ])
}

pub(super) fn kiro_responses_supported_params(
    ignores_required_token_limit: bool,
) -> ProviderParamSupport {
    let token_limit_reason = if ignores_required_token_limit {
        "Kiro Messages accepts the required token limit for compatibility, but ACP cannot enforce it"
    } else {
        "Kiro ACP does not expose output token-limit controls"
    };
    support(&[
        (
            "temperature/top_p",
            "Kiro ACP does not expose sampling controls",
        ),
        (
            "stop/stop_sequences",
            "Kiro ACP does not expose stop-sequence controls",
        ),
        (
            "logprobs/top_logprobs",
            "Kiro ACP does not expose log probabilities",
        ),
        (
            "response_format/text.format[type!=text]",
            "Kiro ACP does not guarantee structured output",
        ),
        ("tool_choice!=auto", "Kiro ACP owns tool selection"),
        (
            "tools/web_search_options",
            "Kiro ACP owns its tool and web-search inventory",
        ),
        (
            "parallel_tool_calls=false",
            "Kiro ACP does not expose parallel tool-call control",
        ),
        (
            "input[*].content[type!=text]",
            "Kiro ACP is initialized as a text-only client",
        ),
        (
            "max_output_tokens/max_tokens/max_completion_tokens",
            token_limit_reason,
        ),
    ])
}
