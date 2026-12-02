//! Gemini bridge value projections from a validated, borrowed JSON tree.

use std::fmt::{self, Write};

use super::tree::{JsonOutput, JsonTree};
use super::{JsonKind, JsonNode};
use crate::KernelError;
use crate::provider_boolean_token::classify_boolean_token;

mod traversal;

use traversal::Collection;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum GeminiValueOperation {
    Strings = 0,
    Paths = 1,
    InputTexts = 2,
    StreamError = 3,
    Boolean = 4,
    MediaObjectIndices = 5,
    ThoughtSignature = 6,
    SystemCorpus = 7,
}

fn string_at<'a>(tree: &JsonTree<'a>, index: Option<usize>) -> Option<&'a str> {
    let node = &tree.nodes[index?];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn signed_integer(raw: &str) -> Option<i64> {
    let digits = raw.strip_prefix('-').unwrap_or(raw);
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

fn stream_error(tree: &JsonTree<'_>, output: &mut JsonOutput) -> fmt::Result {
    let Some(error) = tree.field(0, &["error"]) else {
        return output.write_str("null");
    };
    let code = tree
        .field(error, &["status", "code"])
        .and_then(|code| match tree.nodes[code].kind {
            JsonKind::String => Some(tree.nodes[code].text),
            JsonKind::Number => {
                let raw = tree.raw_value(code);
                signed_integer(raw).map(|_| raw)
            }
            _ => None,
        })
        .unwrap_or("provider_stream_error");
    let message = string_at(tree, tree.field(error, &["message"]))
        .unwrap_or("Gemini stream returned an embedded provider error");
    output.write_char('[')?;
    output.quoted(code)?;
    output.write_char(',')?;
    output.quoted(message)?;
    output.write_char(']')
}

fn boolean(tree: &JsonTree<'_>) -> &'static str {
    let value = match tree.nodes[0].kind {
        JsonKind::True => Some(true),
        JsonKind::False => Some(false),
        JsonKind::String => classify_boolean_token(tree.nodes[0].text.trim()),
        JsonKind::Number => Some(signed_integer(tree.raw_value(0)).is_some_and(|value| value != 0)),
        JsonKind::Null | JsonKind::Object | JsonKind::Array => None,
    };
    match value {
        Some(true) => "true",
        Some(false) => "false",
        None => "null",
    }
}

pub fn gemini_value_projection(
    nodes: &[JsonNode<'_>],
    raw: &str,
    operation: GeminiValueOperation,
) -> Result<Vec<u8>, KernelError> {
    use GeminiValueOperation as Operation;

    let tree = JsonTree::new(nodes, raw)?;
    let mut output = JsonOutput::default();
    match operation {
        Operation::Strings | Operation::Paths | Operation::InputTexts | Operation::StreamError
            if !matches!(nodes[0].kind, JsonKind::Object) =>
        {
            return Err(KernelError::InvalidInput);
        }
        Operation::SystemCorpus if !matches!(nodes[0].kind, JsonKind::Array) => {
            return Err(KernelError::InvalidInput);
        }
        Operation::Strings => traversal::collect(&tree, Collection::Strings, &mut output),
        Operation::Paths => traversal::collect(&tree, Collection::Paths, &mut output),
        Operation::InputTexts => traversal::collect(&tree, Collection::InputTexts, &mut output),
        Operation::StreamError => stream_error(&tree, &mut output),
        Operation::Boolean => output.write_str(boolean(&tree)),
        Operation::MediaObjectIndices => traversal::media_indices(&tree, &mut output),
        Operation::SystemCorpus => traversal::system_corpus(&tree, &mut output),
        Operation::ThoughtSignature => {
            let signature = tree.field(0, &["thoughtSignature", "thought_signature"]);
            match string_at(&tree, signature).filter(|text| !text.trim().is_empty()) {
                Some(text) => output.quoted(text),
                None => output.write_str("null"),
            }
        }
    }
    .map_err(|_| KernelError::Capacity)?;
    Ok(output.into_bytes())
}

/// Models with either version marker require a tool thought signature.
pub fn gemini_model_requires_tool_thought_signature(model: &str) -> Result<bool, KernelError> {
    Ok(model.contains("gemini-3") || model.contains("gemini-4"))
}

/// Borrow the tool name and pattern between the first opening and last closing parenthesis.
pub fn gemini_tool_pattern_parts(value: &str) -> Result<Option<(&str, &str)>, KernelError> {
    let Some((tool, rest)) = value.trim().split_once('(') else {
        return Ok(None);
    };
    let Some((pattern, _)) = rest.rsplit_once(')') else {
        return Ok(None);
    };
    let tool = tool.trim();
    let pattern = pattern.trim();
    Ok((!tool.is_empty() && !pattern.is_empty()).then_some((tool, pattern)))
}

/// Exact, case-sensitive names excluded from a Gemini workspace context scan.
pub fn gemini_skip_context_path_name(name: &str) -> Result<bool, KernelError> {
    Ok(matches!(
        name,
        ".git" | "node_modules" | "target" | "dist" | "build" | "__pycache__" | "vendor"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node<'a>(
        kind: JsonKind,
        key: &'a str,
        text: &'a str,
        parent: Option<usize>,
        first_child: Option<usize>,
        next_sibling: Option<usize>,
    ) -> JsonNode<'a> {
        JsonNode {
            kind,
            key,
            text,
            parent,
            first_child,
            next_sibling,
            raw_start: 0,
            raw_length: 0,
        }
    }

    #[test]
    fn compiled_gemini_media_indices_preserve_content_only_order() {
        let nodes = [
            node(JsonKind::Object, "", "", None, Some(1), None),
            node(
                JsonKind::String,
                "ignored",
                "not media",
                Some(0),
                None,
                Some(2),
            ),
            node(JsonKind::Array, "content", "", Some(0), Some(3), None),
            node(JsonKind::Object, "", "", Some(2), Some(4), Some(5)),
            node(JsonKind::String, "type", "input_file", Some(3), None, None),
            node(JsonKind::Object, "", "", Some(2), Some(6), None),
            node(JsonKind::String, "type", "input_video", Some(5), None, None),
        ];
        assert_eq!(
            gemini_value_projection(&nodes, "", GeminiValueOperation::MediaObjectIndices).unwrap(),
            b"[0,3,5]",
        );
        let scalar = node(JsonKind::String, "", "scalar", None, None, None);
        assert_eq!(
            gemini_value_projection(&[scalar], "", GeminiValueOperation::MediaObjectIndices)
                .unwrap(),
            b"[]",
        );
    }

    #[test]
    fn compiled_gemini_media_indices_walk_deep_flat_tree_without_recursion() {
        let mut nodes = Vec::new();
        for index in 0_usize..4096 {
            nodes.push(node(
                JsonKind::Object,
                if index == 0 { "" } else { "content" },
                "",
                index.checked_sub(1),
                Some(index + 1),
                None,
            ));
        }
        nodes.push(node(
            JsonKind::Object,
            "content",
            "",
            Some(4095),
            None,
            None,
        ));
        let output =
            gemini_value_projection(&nodes, "", GeminiValueOperation::MediaObjectIndices).unwrap();
        let emitted = std::str::from_utf8(&output).unwrap();
        assert!(emitted.starts_with("[0,1,2,3,"));
        assert!(emitted.ends_with(",4094,4095,4096]"));
        assert_eq!(emitted.bytes().filter(|byte| *byte == b',').count(), 4096);
    }

    #[test]
    fn compiled_gemini_system_corpus_escapes_newlines_and_obeys_role() {
        let mut nodes = [
            node(JsonKind::Array, "", "", None, Some(1), None),
            node(JsonKind::Object, "", "", Some(0), Some(2), Some(6)),
            node(JsonKind::String, "role", "system", Some(1), None, Some(3)),
            node(JsonKind::Array, "content", "", Some(1), Some(4), None),
            node(JsonKind::String, "", "ALPHA", Some(3), None, Some(5)),
            node(JsonKind::String, "", "Beta\"\\X", Some(3), None, None),
            node(JsonKind::Object, "", "", Some(0), Some(7), None),
            node(JsonKind::String, "role", "user", Some(6), None, Some(8)),
            node(JsonKind::String, "content", "excluded", Some(6), None, None),
        ];
        let expected = b"\"ALPHA\\nBeta\\\"\\\\X\\n\\n\"";
        assert_eq!(
            gemini_value_projection(&nodes, "", GeminiValueOperation::SystemCorpus).unwrap(),
            expected
        );
        nodes[2].text = "System";
        assert_eq!(
            gemini_value_projection(&nodes, "", GeminiValueOperation::SystemCorpus),
            Ok(b"\"\"".to_vec()),
        );
        nodes[0].first_child = None;
        assert_eq!(
            gemini_value_projection(&nodes[..1], "", GeminiValueOperation::SystemCorpus),
            Ok(b"\"\"".to_vec()),
        );
        let scalar = node(JsonKind::String, "", "", None, None, None);
        assert_eq!(
            gemini_value_projection(&[scalar], "", GeminiValueOperation::SystemCorpus),
            Err(KernelError::InvalidInput),
        );
    }

    #[test]
    fn compiled_gemini_thought_signature_keeps_first_present_priority_and_unicode() {
        let mut nodes = [
            node(JsonKind::Object, "", "", None, Some(1), None),
            node(
                JsonKind::Null,
                "thoughtSignature",
                "",
                Some(0),
                None,
                Some(2),
            ),
            node(
                JsonKind::String,
                "thought_signature",
                "fallback",
                Some(0),
                None,
                None,
            ),
        ];
        let op = GeminiValueOperation::ThoughtSignature;
        assert_eq!(
            gemini_value_projection(&nodes, "", op),
            Ok(b"null".to_vec())
        );
        nodes[1].kind = JsonKind::String;
        nodes[1].text = " signed \u{3000} ";
        assert_eq!(
            gemini_value_projection(&nodes, "", op),
            Ok("\" signed \u{3000} \"".as_bytes().to_vec()),
        );
        nodes[1].text = " \u{3000} ";
        assert_eq!(
            gemini_value_projection(&nodes, "", op),
            Ok(b"null".to_vec())
        );
        nodes[0].first_child = None;
        assert_eq!(
            gemini_value_projection(&nodes[..1], "", op),
            Ok(b"null".to_vec())
        );
        let scalar = node(JsonKind::String, "", "not-object", None, None, None);
        assert_eq!(
            gemini_value_projection(&[scalar], "", op),
            Ok(b"null".to_vec())
        );
    }

    #[test]
    fn gemini_model_signature_uses_case_sensitive_version_markers() {
        for (model, expected) in [
            ("gemini-3", true),
            ("gemini-3.5-flash", true),
            ("prefix-gemini-3", true),
            ("東京-gemini-3-雪", true),
            ("GEMINI-3", false),
            ("gemini-2.5", false),
            ("gemini-30", true),
            ("gemini-3suffix", true),
            ("", false),
        ] {
            assert_eq!(
                gemini_model_requires_tool_thought_signature(model),
                Ok(expected)
            );
        }
    }

    #[test]
    fn compiled_gemini_json_boolean_projector_accepts_non_object_trees() {
        let mut root = node(JsonKind::True, "", "", None, None, None);
        assert_eq!(
            gemini_value_projection(&[root], "true", GeminiValueOperation::Boolean),
            Ok(b"true".to_vec())
        );
        root.kind = JsonKind::False;
        assert_eq!(
            gemini_value_projection(&[root], "false", GeminiValueOperation::Boolean),
            Ok(b"false".to_vec())
        );
        root.kind = JsonKind::String;
        root.text = " \u{2003} YES \u{2003}";
        assert_eq!(
            gemini_value_projection(&[root], "", GeminiValueOperation::Boolean),
            Ok(b"true".to_vec())
        );
        root.text = "other";
        assert_eq!(
            gemini_value_projection(&[root], "", GeminiValueOperation::Boolean),
            Ok(b"null".to_vec())
        );
        root.kind = JsonKind::Number;
        root.text = "";
        for (raw, expected) in [
            ("-9223372036854775808", "true"),
            ("9223372036854775807", "true"),
            ("0", "false"),
            ("18446744073709551615", "false"),
            ("1.0", "false"),
            ("-0.0", "false"),
        ] {
            root.raw_start = 0;
            root.raw_length = raw.len();
            assert_eq!(
                gemini_value_projection(&[root], raw, GeminiValueOperation::Boolean),
                Ok(expected.as_bytes().to_vec()),
                "{raw}",
            );
        }
    }

    #[test]
    fn compiled_gemini_stream_error_reads_serde_number_lexemes_and_missing_errors() {
        let mut nodes = [
            node(JsonKind::Object, "", "", None, Some(1), None),
            node(JsonKind::Object, "error", "", Some(0), Some(2), None),
            node(JsonKind::Number, "status", "", Some(1), None, Some(3)),
            node(JsonKind::String, "message", "🚀", Some(1), None, None),
        ];
        nodes[2].raw_length = 3;
        let op = GeminiValueOperation::StreamError;
        assert_eq!(
            gemini_value_projection(&nodes, "404", op).unwrap(),
            "[\"404\",\"🚀\"]".as_bytes(),
        );
        nodes[2].raw_length = 4;
        assert_eq!(
            gemini_value_projection(&nodes, "1.25", op).unwrap(),
            "[\"provider_stream_error\",\"🚀\"]".as_bytes(),
        );
        nodes[2].raw_length = 20;
        assert_eq!(
            gemini_value_projection(&nodes, "18446744073709551615", op).unwrap(),
            "[\"provider_stream_error\",\"🚀\"]".as_bytes(),
        );
        nodes[2].kind = JsonKind::String;
        nodes[2].raw_length = 0;
        nodes[2].text = "";
        assert_eq!(
            gemini_value_projection(&nodes, "", op).unwrap(),
            "[\"\",\"🚀\"]".as_bytes(),
        );
        nodes[0].first_child = None;
        assert_eq!(
            gemini_value_projection(&nodes[..1], "", op),
            Ok(b"null".to_vec())
        );
    }

    #[test]
    fn compiled_gemini_scalar_tool_parts_preserves_unicode_whitespace_and_last_close() {
        for (input, expected) in [
            ("tool(regex)", Some(("tool", "regex"))),
            (
                "  \u{2003}tool \u{2003}( \u{2003}東京.*\u{2003} ) extra",
                Some(("tool", "東京.*")),
            ),
            ("func(a(b)c)", Some(("func", "a(b)c"))),
            ("func(a)b(c) tail", Some(("func", "a)b(c"))),
            (
                "prefix(before) trailing )",
                Some(("prefix", "before) trailing")),
            ),
            ("()", None),
            ("tool()", None),
            ("(pattern)", None),
            ("tool(pattern", None),
            ("tool)pattern(", None),
            (" \u{2003} ", None),
            ("", None),
            ("🚀(a)", Some(("🚀", "a"))),
        ] {
            assert_eq!(gemini_tool_pattern_parts(input), Ok(expected), "{input:?}");
        }
    }

    #[test]
    fn compiled_gemini_scalar_context_names_use_exact_case() {
        for (name, excluded) in [
            (".git", true),
            ("node_modules", true),
            ("target", true),
            ("dist", true),
            ("build", true),
            ("__pycache__", true),
            ("vendor", true),
            ("GIT", false),
            (".GIT", false),
            ("node-modules", false),
            (" target", false),
            ("vendor/", false),
            ("", false),
            ("🚀", false),
        ] {
            assert_eq!(gemini_skip_context_path_name(name), Ok(excluded));
        }
    }

    #[test]
    fn compiled_gemini_value_walks_nested_arrays_and_selected_object_content() {
        let nodes = [
            node(JsonKind::Object, "", "", None, Some(1), None),
            node(JsonKind::Array, "value", "", Some(0), Some(2), None),
            node(JsonKind::String, "", "first", Some(1), None, Some(3)),
            node(JsonKind::Object, "", "", Some(1), Some(4), Some(7)),
            node(JsonKind::String, "text", "name", Some(3), None, Some(5)),
            node(JsonKind::Array, "content", "", Some(3), Some(6), None),
            node(JsonKind::String, "", "  nested 🚀  ", Some(5), None, None),
            node(JsonKind::String, "", "last", Some(1), None, None),
        ];
        assert_eq!(
            gemini_value_projection(&nodes, "", GeminiValueOperation::Strings).unwrap(),
            b"[\"first\",\"last\"]"
        );
        assert_eq!(
            gemini_value_projection(&nodes, "", GeminiValueOperation::Paths).unwrap(),
            b"[\"first\",\"last\"]"
        );
        assert_eq!(
            gemini_value_projection(&nodes, "", GeminiValueOperation::InputTexts).unwrap(),
            "[\"first\",\"name\",\"  nested 🚀  \",\"last\"]".as_bytes()
        );
    }

    #[test]
    fn gemini_value_projection_rejects_bad_links_and_raw_utf8_boundaries() {
        let nodes = [
            node(JsonKind::Object, "", "", None, Some(1), None),
            node(JsonKind::String, "value", "hello", Some(0), None, None),
        ];
        let operation = GeminiValueOperation::Strings;
        let mut bad_links = nodes;
        bad_links[1].next_sibling = Some(1);
        assert_eq!(
            gemini_value_projection(&bad_links, "", operation),
            Err(KernelError::InvalidInput)
        );
        let mut bad_span = nodes;
        bad_span[1].raw_start = 1;
        bad_span[1].raw_length = 1;
        assert_eq!(
            gemini_value_projection(&bad_span, "é", operation),
            Err(KernelError::InvalidInput)
        );
    }
}
