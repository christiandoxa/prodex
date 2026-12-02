//! Chat-compatible tool-call classification and namespace decoding.

use crate::KernelError;

/// Return the original namespace and tool-name slices when the name is qualified.
pub fn split_flat_namespace_tool_name(name: &str) -> Result<Option<(&str, &str)>, KernelError> {
    Ok(crate::json::chat_tool_names::split_flat_namespace(name))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatCompatibleToolCallKind {
    InvalidFunction,
    InvalidName,
    ToolSearch,
    ApplyPatch,
    Function,
}

/// Classify a chat-compatible tool call using its original name.
pub fn chat_compatible_tool_call_kind(
    function_present: bool,
    name: Option<&str>,
) -> Result<ChatCompatibleToolCallKind, KernelError> {
    use ChatCompatibleToolCallKind::*;
    Ok(match (function_present, name) {
        (false, _) => InvalidFunction,
        (true, Some("tool_search")) => ToolSearch,
        (true, Some("apply_patch")) => ApplyPatch,
        (true, Some(name)) if !name.trim().is_empty() => Function,
        (true, _) => InvalidName,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_compatible_tool_call_kind_preserves_special_names_and_unicode_validation() {
        use ChatCompatibleToolCallKind::*;
        for (present, name, expected) in [
            (false, None, InvalidFunction),
            (false, Some("tool_search"), InvalidFunction),
            (true, None, InvalidName),
            (true, Some(""), InvalidName),
            (true, Some("  \t\u{3000}"), InvalidName),
            (true, Some("tool_search"), ToolSearch),
            (true, Some("apply_patch"), ApplyPatch),
            (true, Some("tool_search "), Function),
            (true, Some("Tool_Search"), Function),
            (true, Some("apply_patch\u{2003}"), Function),
            (true, Some("functions__读取🔥"), Function),
            (true, Some("shell"), Function),
        ] {
            assert_eq!(
                chat_compatible_tool_call_kind(present, name).unwrap(),
                expected,
                "present={present} name={name:?}",
            );
        }
    }

    #[test]
    fn chat_namespace_decoder_preserves_delimiter_precedence_and_unicode() {
        for (name, expected) in [
            ("", None),
            ("shell", None),
            ("shell--exec", Some(("shell", "exec"))),
            ("a--b--c", Some(("a--b", "c"))),
            ("--leading", None),
            ("trailing--", None),
            (" -- x", None),
            (
                "mcp__prodex_sqz__sqz_read_file",
                Some(("mcp__prodex_sqz", "sqz_read_file")),
            ),
            ("mcp____foo", Some(("mcp__", "foo"))),
            ("mcp__prodex__foo--bar", Some(("mcp__prodex__foo", "bar"))),
            ("mcp__prodex__foo--", Some(("mcp__prodex", "foo--"))),
            ("mcp__prodex__ ", None),
            ("mcp__repo__東京🔥", Some(("mcp__repo", "東京🔥"))),
            ("日本語--🔥", Some(("日本語", "🔥"))),
            ("mcp__repo--_tool", Some(("mcp__repo", "_tool"))),
        ] {
            assert_eq!(
                split_flat_namespace_tool_name(name).unwrap(),
                expected,
                "{name:?}"
            );
        }
    }
}
