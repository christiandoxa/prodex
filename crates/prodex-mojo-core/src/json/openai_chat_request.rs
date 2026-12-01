//! Chat-request mapping and ordered public-field validation.

use std::fmt::{self, Write};

use super::tree::{JsonOutput, JsonTree};
use super::{JsonKind, JsonNode};
use crate::MojoError;

mod messages;
mod validation;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenAiChatRequestTransform {
    Body(Vec<u8>),
    Rejected(String),
}

pub fn transform_openai_chat_request(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<OpenAiChatRequestTransform, MojoError> {
    let tree = JsonTree::new(nodes, raw)?;
    let provider = field_text(&tree, 0, &["provider"]).ok_or(MojoError::InvalidInput)?;
    let default_model = field_text(&tree, 0, &["default_model"]).ok_or(MojoError::InvalidInput)?;
    let request = tree.field(0, &["request"]).ok_or(MojoError::InvalidInput)?;
    if !matches!(tree.nodes[request].kind, JsonKind::Object) {
        return Ok(OpenAiChatRequestTransform::Rejected(
            "Responses request body must be a JSON object".to_owned(),
        ));
    }
    if let Some(issue) = validation::mapping_issue(&tree, request) {
        return diagnostic(provider, issue).map(OpenAiChatRequestTransform::Rejected);
    }
    let mut messages = messages::read(&tree, request).peekable();
    if messages.peek().is_none() {
        return Ok(OpenAiChatRequestTransform::Rejected(
            "Responses request must include a textual input or messages array".to_owned(),
        ));
    }
    let model = field_text(&tree, request, &["model"])
        .or_else(|| field_text(&tree, 0, &["input_model"]))
        .unwrap_or(default_model);

    let mut output = JsonOutput::default();
    write_body(&mut output, &tree, request, messages, model).map_err(|_| MojoError::Capacity)?;
    Ok(OpenAiChatRequestTransform::Body(output.into_bytes()))
}

/// Validate the optional public fields in a borrowed request tree.
pub fn chat_compatible_request_shape_error(
    nodes: &[JsonNode<'_>],
    provider: &str,
) -> Result<Option<String>, MojoError> {
    let tree = JsonTree::new(nodes, provider)?;
    validation::shape_issue(&tree)
        .map(|issue| diagnostic(provider, issue))
        .transpose()
}

fn diagnostic(provider: &str, issue: &str) -> Result<String, MojoError> {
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

fn write_body<'a>(
    output: &mut JsonOutput,
    tree: &JsonTree<'a>,
    request: usize,
    messages: impl Iterator<Item = messages::Message<'a>>,
    model: &str,
) -> fmt::Result {
    let field = |keys: &[&str]| tree.field(request, keys);
    output.write_char('{')?;
    for (key, index) in [
        ("frequency_penalty", field(&["frequency_penalty"])),
        (
            "max_tokens",
            field(&["max_completion_tokens", "max_output_tokens", "max_tokens"]),
        ),
    ] {
        if let Some(index) = index {
            write!(output, "\"{key}\":{},", tree.raw_value(index))?;
        }
    }

    output.write_str(r#""messages":["#)?;
    for (index, message) in messages.enumerate() {
        if index != 0 {
            output.write_char(',')?;
        }
        message.write(output, tree)?;
    }
    output.write_str(r#"],"model":"#)?;
    output.quoted(model)?;
    write_options(
        output,
        tree,
        request,
        &["parallel_tool_calls", "presence_penalty", "seed", "stop"],
    )?;

    let stream =
        field(&["stream"]).is_some_and(|index| matches!(tree.nodes[index].kind, JsonKind::True));
    write!(output, ",\"stream\":{stream}")?;
    write_options(
        output,
        tree,
        request,
        &["temperature", "tool_choice", "tools", "top_p", "user"],
    )?;
    output.write_char('}')
}

fn write_options(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    request: usize,
    names: &[&str],
) -> fmt::Result {
    for &key in names {
        if let Some(index) = tree.field(request, &[key]) {
            write!(output, ",\"{key}\":{}", tree.raw_value(index))?;
        }
    }
    Ok(())
}

fn text<'a>(tree: &JsonTree<'a>, index: Option<usize>) -> Option<&'a str> {
    let node = &tree.nodes[index?];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn field_text<'a>(tree: &JsonTree<'a>, parent: usize, keys: &[&str]) -> Option<&'a str> {
    text(tree, tree.field(parent, keys))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(model: &str) -> [JsonNode<'_>; 2] {
        let root = JsonNode {
            kind: JsonKind::Object,
            first_child: Some(1),
            next_sibling: None,
            parent: None,
            key: "",
            text: "",
            raw_start: 0,
            raw_length: 0,
        };
        [
            root,
            JsonNode {
                kind: JsonKind::String,
                first_child: None,
                parent: Some(0),
                key: "model",
                text: model,
                ..root
            },
        ]
    }

    #[test]
    fn compiled_shape_preserves_unicode_model_and_missing_fields() {
        for (model, error) in [
            (" 東京🧭 ", None),
            ("\u{200b}", None),
            ("\0", None),
            (
                " \t\u{85}\u{a0}\u{2003}\u{3000}",
                Some("Gemini model must not be empty"),
            ),
            ("", Some("Gemini model must not be empty")),
        ] {
            assert_eq!(
                chat_compatible_request_shape_error(&request(model), "Gemini").unwrap(),
                error.map(str::to_string),
            );
        }
        let mut nodes = request("");
        nodes[0].first_child = None;
        assert_eq!(
            chat_compatible_request_shape_error(&nodes, "Gemini"),
            Ok(None)
        );
        nodes[0].first_child = Some(1);
        nodes[1].kind = JsonKind::Null;
        assert_eq!(
            chat_compatible_request_shape_error(&nodes, "Gemini").unwrap(),
            Some("Gemini model must be a string".to_string()),
        );
    }

    #[test]
    fn compiled_shape_rejects_malformed_context_and_tree() {
        let mut nodes = request("model");
        nodes[0].first_child = Some(99);
        assert_eq!(
            chat_compatible_request_shape_error(&nodes, "Gemini"),
            Err(MojoError::InvalidInput)
        );
        nodes[0].first_child = Some(0);
        assert_eq!(
            chat_compatible_request_shape_error(&nodes, "Gemini"),
            Err(MojoError::InvalidInput)
        );
    }

    #[test]
    fn chat_request_shape_preserves_error_precedence_and_provider_label() {
        let [root, model] = request("model");
        let mut nodes = [
            root,
            JsonNode {
                kind: JsonKind::Null,
                next_sibling: Some(2),
                ..model
            },
            JsonNode {
                kind: JsonKind::Null,
                key: "stream",
                next_sibling: Some(3),
                ..model
            },
            JsonNode {
                kind: JsonKind::Number,
                key: "instructions",
                next_sibling: Some(4),
                ..model
            },
            JsonNode {
                kind: JsonKind::Null,
                key: "previous_response_id",
                ..model
            },
        ];
        for (index, kind, issue) in [
            (1, JsonKind::String, "model must be a string"),
            (2, JsonKind::False, "stream must be a boolean"),
            (3, JsonKind::String, "instructions must be a string"),
            (4, JsonKind::String, "previous_response_id must be a string"),
        ] {
            assert_eq!(
                chat_compatible_request_shape_error(&nodes, "Gemini").unwrap(),
                Some(format!("Gemini {issue}"))
            );
            nodes[index].kind = kind;
        }
        assert_eq!(
            chat_compatible_request_shape_error(&nodes, "Gemini"),
            Ok(None)
        );

        let root = JsonNode {
            kind: JsonKind::Null,
            first_child: None,
            ..root
        };
        assert_eq!(
            chat_compatible_request_shape_error(&[root], " 東京\n\0 ").unwrap(),
            Some(" 東京\n\0  request body must be a JSON object".to_string())
        );
    }
}
