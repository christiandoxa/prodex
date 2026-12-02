use crate::KernelError;

#[path = "gemini_compact_snippet/summary.rs"]
mod summary;
#[path = "gemini_compact_snippet/truncation.rs"]
mod truncation;

pub use summary::{
    format_gemini_local_compact_summary, format_gemini_semantic_continuation_summary,
    plan_gemini_semantic_compact_indices,
};
pub use truncation::{truncate_gemini_compact_utf8, truncate_gemini_compact_utf8_edges};

use truncation::CompactText;

#[derive(Debug, Clone, Copy, Default)]
pub struct GeminiCompactSnippetInput<'a> {
    pub item_type: Option<&'a str>,
    pub role: Option<&'a str>,
    pub name: Option<&'a str>,
    pub call_id: Option<&'a str>,
    pub content: Option<&'a str>,
    pub text: Option<&'a str>,
    pub arguments: Option<&'a str>,
    pub tool_input: Option<&'a str>,
    pub tool_output: Option<&'a str>,
    pub action: Option<&'a str>,
    pub summary: Option<&'a str>,
    pub generic: Option<&'a str>,
}

pub fn format_gemini_compact_snippet(
    input: GeminiCompactSnippetInput<'_>,
    max_bytes: usize,
) -> Result<Option<String>, KernelError> {
    let mut output = CompactText::new(max_bytes)?;
    let call_id = input.call_id.unwrap_or("unknown");
    match input.item_type {
        Some("message") => {
            let role = input.role.unwrap_or("unknown");
            let text = input.content.or(input.text).unwrap_or_default();
            if text.trim().is_empty() {
                output.append(&[role, " message with no text content"])?;
            } else {
                output.append(&[role, " message: ", text])?;
            }
        }
        Some("function_call") => output.append(&[
            "tool call ",
            input.name.unwrap_or("function"),
            " (",
            call_id,
            "): ",
            input.arguments.unwrap_or_default(),
        ])?,
        Some("custom_tool_call") => output.append(&[
            "custom tool call ",
            input.name.unwrap_or("custom_tool"),
            " (",
            call_id,
            "): ",
            input.tool_input.unwrap_or_default(),
        ])?,
        Some("function_call_output" | "custom_tool_call_output") => output.append(&[
            "tool output ",
            call_id,
            ": ",
            input.tool_output.unwrap_or_default(),
        ])?,
        Some("local_shell_call") => {
            output.append(&[
                "local shell call ",
                call_id,
                ": ",
                input.action.unwrap_or_default(),
            ])?;
        }
        Some("web_search_call") => {
            output.append(&["web search: ", input.action.unwrap_or_default()])?
        }
        Some("reasoning") => {
            let summary = input.summary.unwrap_or_default();
            if summary.trim().is_empty() {
                return Ok(None);
            }
            output.append(&["reasoning summary: ", summary])?;
        }
        _ => {
            let generic = input.generic.unwrap_or_default();
            if generic.trim().is_empty() {
                return Ok(None);
            }
            output.append(&[input.item_type.unwrap_or("item"), ": ", generic])?;
        }
    }
    output.finish().map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_snippet_formats_by_type_and_preserves_content_presence() {
        assert_eq!(
            format_gemini_compact_snippet(
                GeminiCompactSnippetInput {
                    item_type: Some("message"),
                    role: Some("user"),
                    content: Some("hello"),
                    ..Default::default()
                },
                768,
            )
            .unwrap()
            .as_deref(),
            Some("user message: hello")
        );
        assert_eq!(
            format_gemini_compact_snippet(
                GeminiCompactSnippetInput {
                    item_type: Some("message"),
                    content: Some("   "),
                    text: Some("ignored fallback"),
                    ..Default::default()
                },
                768,
            )
            .unwrap()
            .as_deref(),
            Some("unknown message with no text content")
        );
        assert_eq!(
            format_gemini_compact_snippet(
                GeminiCompactSnippetInput {
                    item_type: Some("function_call"),
                    arguments: Some("{}"),
                    ..Default::default()
                },
                768,
            )
            .unwrap()
            .as_deref(),
            Some("tool call function (unknown): {}")
        );
        assert_eq!(
            format_gemini_compact_snippet(
                GeminiCompactSnippetInput {
                    item_type: Some("reasoning"),
                    summary: Some(" \t"),
                    ..Default::default()
                },
                768,
            )
            .unwrap(),
            None
        );
        assert_eq!(
            format_gemini_compact_snippet(
                GeminiCompactSnippetInput {
                    item_type: Some("unknown_kind"),
                    generic: Some("value"),
                    ..Default::default()
                },
                768,
            )
            .unwrap()
            .as_deref(),
            Some("unknown_kind: value")
        );
        let long = "月".repeat(1_000);
        let snippet = format_gemini_compact_snippet(
            GeminiCompactSnippetInput {
                item_type: Some("web_search_call"),
                action: Some(&long),
                ..Default::default()
            },
            64,
        )
        .unwrap()
        .unwrap();
        assert!(snippet.len() <= 64);
        assert!(snippet.ends_with("\n[truncated]"));
        assert!(std::str::from_utf8(snippet.as_bytes()).is_ok());
    }

    #[test]
    fn local_compact_summary_keeps_recent_items_and_indents_lines() {
        let snippets = (0..26)
            .map(|index| format!("snippet-{index}\nnext"))
            .collect::<Vec<_>>();
        let summary =
            format_gemini_local_compact_summary(Some("  gemini-test  "), &snippets, 30, 24 * 1024)
                .unwrap();
        assert!(summary.starts_with("Local Prodex compact fallback summary.\n\nModel: gemini-test\nOriginal input items: 30\nRetained recent items: 24\n\nRecent conversation and tool state:\n"));
        assert!(!summary.contains("- snippet-0\n"));
        assert!(!summary.contains("- snippet-1\n"));
        assert!(summary.contains("- snippet-2\n  next\n"));
        assert!(summary.contains("- snippet-25\n  next\n"));
        let empty = format_gemini_local_compact_summary(Some("   "), &[], 0, 24 * 1024).unwrap();
        assert!(empty.contains("Model: unknown"));
        assert!(empty.contains("- No parseable recent message or tool content was found."));
    }

    #[test]
    fn semantic_compact_indices_keep_the_latest_user_and_later_tool() {
        let item_types = [
            Some("function_call_output"),
            Some("message"),
            Some("function_call_output"),
            Some("message"),
            Some("function_call_output"),
            Some("custom_tool_call_output"),
        ];
        let roles = [None, Some("user"), None, Some("user"), None, None];
        assert_eq!(
            plan_gemini_semantic_compact_indices(&item_types, &roles).unwrap(),
            (Some(3), Some(5))
        );
        assert_eq!(
            plan_gemini_semantic_compact_indices(&[Some("message")], &[Some("assistant")]).unwrap(),
            (None, None)
        );
        assert_eq!(
            plan_gemini_semantic_compact_indices(&[Some("message")], &[]),
            Err(KernelError::InvalidInput)
        );
    }

    #[test]
    fn semantic_continuation_summary_preserves_section_order() {
        let summary = format_gemini_semantic_continuation_summary(
            "  semantic state  ",
            Some("  finish this  "),
            Some("  tool result  "),
            24 * 1024,
        )
        .unwrap();
        assert_eq!(
            summary,
            "Active user request that must still be completed:\nfinish this\n\nLatest tool result after the active request:\ntool result\n\nSemantic continuation summary:\nsemantic state\n\nContinue the active user request. Do not merely acknowledge repository, optimizer, or environment instructions."
        );
        let without_optional =
            format_gemini_semantic_continuation_summary("semantic", Some("   "), None, 24 * 1024)
                .unwrap();
        assert!(!without_optional.contains("Active user request"));
        assert!(without_optional.starts_with("Semantic continuation summary:\nsemantic"));
    }

    #[test]
    fn compact_truncation_limits_markers_and_keeps_utf8_boundaries() {
        let text = "月".repeat(100);
        for maximum in [0, 1, 12, 64, 512] {
            let tail = truncate_gemini_compact_utf8(&text, maximum).unwrap();
            let edges = truncate_gemini_compact_utf8_edges(&text, maximum).unwrap();
            assert!(tail.len() <= maximum);
            assert!(edges.len() <= maximum);
            assert!(std::str::from_utf8(tail.as_bytes()).is_ok());
            assert!(std::str::from_utf8(edges.as_bytes()).is_ok());
        }
        assert_eq!(truncate_gemini_compact_utf8("abcdef", 6).unwrap(), "abcdef");
        assert_eq!(
            truncate_gemini_compact_utf8_edges("abcdef", 6).unwrap(),
            "abcdef"
        );
        assert_eq!(
            truncate_gemini_compact_utf8_edges("abcdef", 3).unwrap(),
            "\n[."
        );
        assert_eq!(
            format_gemini_compact_snippet(
                GeminiCompactSnippetInput {
                    item_type: Some("message"),
                    role: Some("界"),
                    content: Some("hello"),
                    ..Default::default()
                },
                14,
            )
            .unwrap()
            .as_deref(),
            Some("\n[truncated]")
        );
    }
}
