//! Provider-labelled messages for rejected DeepSeek or Kiro tool shapes.

use super::super::deepseek_request_diagnostic::render_message;
use crate::KernelError;

/// Renders an issue emitted by request tool validation.
pub fn deepseek_tool_shape_issue_message(
    issue: i64,
    provider_label: &str,
    detail: &str,
) -> Result<String, KernelError> {
    let plain = |message| [message, "", ""];
    let [prefix, detail, suffix] = match issue {
        i64::MIN..=0 => return Err(KernelError::InvalidInput),
        1 => plain(" tools must be an array"),
        2 => plain(" tools entries must be objects"),
        3 => [" tool type `", detail, "` is not supported"],
        4 => plain(" tool description must be a string"),
        5 => plain(" function description must be a string"),
        6 => plain(" function strict must be a boolean"),
        7 => plain(" tool strict must be a boolean"),
        8 => [" ", detail, " tools require a name"],
        9 => plain(" custom tools cannot preserve strict=true through the function wrapper"),
        10 => plain(" custom tool format must be an object"),
        11 => plain(" custom tool format.type must be a string"),
        12 => plain(" namespace tools require a name"),
        13 => [" namespace tool `", detail, "` requires a tools array"],
        14 => [" namespace tool `", detail, "` requires at least one tool"],
        15 => [" namespace tool `", detail, "` entries must be objects"],
        16 => plain(" namespace function description must be a string"),
        17 => plain(" namespace function strict must be a boolean"),
        18 => [
            " namespace tool `",
            detail,
            "` entries must be function tools",
        ],
        19 => [
            " namespace tool `",
            detail,
            "` function entries require a name",
        ],
        20 => plain(" MCP function tools require a name"),
        21 => [" MCP function tool `", detail, "` requires a schema"],
        22 => plain(" MCP toolsets require a server name"),
        23 => [
            " MCP toolset `",
            detail,
            "` requires allowed_tools or enabled configs",
        ],
        _ => plain(" tools shape validation returned an unknown result"),
    };
    render_message([provider_label, prefix, detail, suffix])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_shape_messages_cover_all_issue_codes_and_provider_labels() {
        let cases: &[(i64, &str)] = &[
            (1, " tools must be an array"),
            (2, " tools entries must be objects"),
            (3, " tool type `` is not supported"),
            (4, " tool description must be a string"),
            (5, " function description must be a string"),
            (6, " function strict must be a boolean"),
            (7, " tool strict must be a boolean"),
            (8, "  tools require a name"),
            (
                9,
                " custom tools cannot preserve strict=true through the function wrapper",
            ),
            (10, " custom tool format must be an object"),
            (11, " custom tool format.type must be a string"),
            (12, " namespace tools require a name"),
            (13, " namespace tool `` requires a tools array"),
            (14, " namespace tool `` requires at least one tool"),
            (15, " namespace tool `` entries must be objects"),
            (16, " namespace function description must be a string"),
            (17, " namespace function strict must be a boolean"),
            (18, " namespace tool `` entries must be function tools"),
            (19, " namespace tool `` function entries require a name"),
            (20, " MCP function tools require a name"),
            (21, " MCP function tool `` requires a schema"),
            (22, " MCP toolsets require a server name"),
            (
                23,
                " MCP toolset `` requires allowed_tools or enabled configs",
            ),
            (24, " tools shape validation returned an unknown result"),
        ];
        for provider in ["DeepSeek", "Kiro", "Provider🔥"] {
            for &(issue, suffix) in cases {
                assert_eq!(
                    deepseek_tool_shape_issue_message(issue, provider, "").unwrap(),
                    format!("{provider}{suffix}"),
                    "{provider:?}/{issue}",
                );
            }
        }
        for (issue, provider, detail, expected) in [
            (
                3,
                "DeepSeek",
                "file_search",
                "DeepSeek tool type `file_search` is not supported",
            ),
            (8, "Kiro", "mcp", "Kiro mcp tools require a name"),
            (
                13,
                "Kiro",
                "ns 東京🧭",
                "Kiro namespace tool `ns 東京🧭` requires a tools array",
            ),
            (
                14,
                "Kiro",
                "ns",
                "Kiro namespace tool `ns` requires at least one tool",
            ),
            (
                15,
                "Kiro",
                "ns",
                "Kiro namespace tool `ns` entries must be objects",
            ),
            (
                18,
                "Kiro",
                "ns",
                "Kiro namespace tool `ns` entries must be function tools",
            ),
            (
                19,
                "Kiro",
                "ns",
                "Kiro namespace tool `ns` function entries require a name",
            ),
            (
                21,
                "DeepSeek",
                "tool",
                "DeepSeek MCP function tool `tool` requires a schema",
            ),
            (
                23,
                "DeepSeek",
                "server",
                "DeepSeek MCP toolset `server` requires allowed_tools or enabled configs",
            ),
        ] {
            assert_eq!(
                deepseek_tool_shape_issue_message(issue, provider, detail).unwrap(),
                expected,
                "{issue}/{detail:?}",
            );
        }
    }

    #[test]
    fn tool_shape_issue_rejects_nonpositive_tags() {
        for issue in [i64::MIN, -1, 0] {
            assert_eq!(
                deepseek_tool_shape_issue_message(issue, "Kiro", ""),
                Err(KernelError::InvalidInput),
            );
        }
    }
}
