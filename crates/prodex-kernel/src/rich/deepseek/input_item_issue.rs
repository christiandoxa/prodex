//! Provider-labelled messages for rejected Responses input items.

use super::super::deepseek_request_diagnostic::render_message;
use crate::KernelError;

/// Renders an input-item issue emitted by the DeepSeek or Kiro adapter.
/// Unknown positive issue tags preserve the generic diagnostic.
pub fn deepseek_input_item_issue_message(
    issue: u64,
    provider_label: &str,
    detail: &str,
) -> Result<String, KernelError> {
    let plain = |message| [message, "", ""];
    let [prefix, detail, suffix] = match issue {
        0 => return Err(KernelError::InvalidInput),
        1 => plain(" input items must be objects"),
        2 => plain(
            " chat prefix completion requires the beta chat endpoint, which is outside this Responses adapter",
        ),
        3 => plain(" message role must be a string"),
        4 => [
            " message role `",
            detail,
            "` is not supported by this Responses adapter",
        ],
        5 => plain(" message content must be a string, object, or array"),
        6 => plain(
            " per-message cache_control is not supported by this Responses adapter because DeepSeek context caching is automatic",
        ),
        7 => plain(
            " text-only adapter does not support object message content parts without text or type",
        ),
        8 => [
            " text-only adapter does not support message content part type `",
            detail,
            "`",
        ],
        10 => plain(" input tool items require a call_id"),
        11 => plain(" input tool call items require a function name"),
        12 => plain(" input tool output items require output content"),
        13 => plain(" local_shell_call action.command must be an array of strings"),
        14 => plain(" local_shell_call requires a command"),
        15 => [
            " input item type `",
            detail,
            "` is not supported by this Responses adapter",
        ],
        16 | 21 => plain(" text content parts require a text field"),
        17 | 19 => plain(" input_text content parts require a text field"),
        18 | 20 => plain(" output_text content parts require a text field"),
        _ => plain(" input item validation returned an unknown result"),
    };
    render_message([provider_label, prefix, detail, suffix])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_item_issue_messages_match_every_existing_provider_contract() {
        let cases: &[(u64, &str)] = &[
            (1, " input items must be objects"),
            (
                2,
                " chat prefix completion requires the beta chat endpoint, which is outside this Responses adapter",
            ),
            (3, " message role must be a string"),
            (
                4,
                " message role `` is not supported by this Responses adapter",
            ),
            (5, " message content must be a string, object, or array"),
            (
                6,
                " per-message cache_control is not supported by this Responses adapter because DeepSeek context caching is automatic",
            ),
            (
                7,
                " text-only adapter does not support object message content parts without text or type",
            ),
            (
                8,
                " text-only adapter does not support message content part type ``",
            ),
            (9, " input item validation returned an unknown result"),
            (10, " input tool items require a call_id"),
            (11, " input tool call items require a function name"),
            (12, " input tool output items require output content"),
            (
                13,
                " local_shell_call action.command must be an array of strings",
            ),
            (14, " local_shell_call requires a command"),
            (
                15,
                " input item type `` is not supported by this Responses adapter",
            ),
            (16, " text content parts require a text field"),
            (17, " input_text content parts require a text field"),
            (18, " output_text content parts require a text field"),
            (19, " input_text content parts require a text field"),
            (20, " output_text content parts require a text field"),
            (21, " text content parts require a text field"),
            (22, " input item validation returned an unknown result"),
        ];
        for provider in ["DeepSeek", "Kiro", "Provider🔥"] {
            for &(tag, suffix) in cases {
                assert_eq!(
                    deepseek_input_item_issue_message(tag, provider, "").unwrap(),
                    format!("{provider}{suffix}"),
                    "{provider:?}/{tag}",
                );
            }
        }
        assert_eq!(
            deepseek_input_item_issue_message(4, "Kiro", "critic").unwrap(),
            "Kiro message role `critic` is not supported by this Responses adapter",
        );
        assert_eq!(
            deepseek_input_item_issue_message(8, "DeepSeek", "image_東京🧭").unwrap(),
            "DeepSeek text-only adapter does not support message content part type `image_東京🧭`",
        );
        assert_eq!(
            deepseek_input_item_issue_message(15, "Kiro", "future_type").unwrap(),
            "Kiro input item type `future_type` is not supported by this Responses adapter",
        );
    }

    #[test]
    fn input_item_issue_rejects_zero_tag() {
        assert_eq!(
            deepseek_input_item_issue_message(0, "Kiro", ""),
            Err(KernelError::InvalidInput),
        );
    }
}
