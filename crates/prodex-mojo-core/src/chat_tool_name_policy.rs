//! Chat-compatible tool-call classification and namespace decoding.

use crate::MojoError;

unsafe extern "C" {
    fn prodex_chat_compatible_tool_call_kind_v1(
        abi_version: i64,
        function_present: i64,
        name_present: i64,
        name_address: u64,
        name_length: i64,
        output_address: u64,
    ) -> i64;

}

/// Return the original namespace and tool-name slices when the name is qualified.
pub fn split_flat_namespace_tool_name(name: &str) -> Result<Option<(&str, &str)>, MojoError> {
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

/// Mojo owns chat-compatible tool-call name validity and special-tool
/// classification. The Rust host still parses JSON and materializes tool
/// response plans, but must not duplicate the classifier on ABI failures.
pub fn chat_compatible_tool_call_kind(
    function_present: bool,
    name: Option<&str>,
) -> Result<ChatCompatibleToolCallKind, MojoError> {
    let name_value = name.unwrap_or("");
    let mut result = -1_i64;
    let status = unsafe {
        prodex_chat_compatible_tool_call_kind_v1(
            1,
            i64::from(function_present),
            i64::from(name.is_some()),
            name_value.as_ptr() as usize as u64,
            i64::try_from(name_value.len()).map_err(|_| MojoError::InvalidInput)?,
            (&mut result as *mut i64) as usize as u64,
        )
    };
    match status {
        0 => {}
        1 => return Err(MojoError::InvalidInput),
        4 => return Err(MojoError::AbiMismatch),
        _ => return Err(MojoError::InvalidOutput),
    }
    match result {
        0 => Ok(ChatCompatibleToolCallKind::InvalidFunction),
        1 => Ok(ChatCompatibleToolCallKind::InvalidName),
        2 => Ok(ChatCompatibleToolCallKind::ToolSearch),
        3 => Ok(ChatCompatibleToolCallKind::ApplyPatch),
        4 => Ok(ChatCompatibleToolCallKind::Function),
        _ => Err(MojoError::InvalidOutput),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiled_chat_compatible_tool_call_kind_preserves_special_names_and_unicode_validation() {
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
    fn compiled_chat_compatible_tool_call_kind_abi_rejects_invalid_flags_utf8_and_pointers() {
        let name = b"tool_search";
        let source = name.as_ptr() as usize as u64;
        let mut result = 99_i64;
        let dest = (&mut result as *mut i64) as usize as u64;
        let invoke = |version, function, present, address, length, output| unsafe {
            prodex_chat_compatible_tool_call_kind_v1(
                version, function, present, address, length, output,
            )
        };
        assert_eq!(invoke(2, 1, 1, source, 11, dest), 4);
        assert_eq!(invoke(1, 2, 1, source, 11, dest), 1);
        assert_eq!(invoke(1, 1, 2, source, 11, dest), 1);
        assert_eq!(invoke(1, 1, 1, 0, 11, dest), 1);
        assert_eq!(invoke(1, 1, 1, source, -1, dest), 1);
        assert_eq!(invoke(1, 1, 1, source, 11, 0), 1);
        let invalid = [0xff_u8];
        assert_eq!(
            invoke(1, 1, 1, invalid.as_ptr() as usize as u64, 1, dest),
            1,
        );
        assert_eq!(result, 99);
    }

    #[test]
    fn compiled_chat_namespace_decoder_preserves_delimiter_precedence_and_unicode() {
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
