use crate::{
    KernelError,
    json::{JsonKind, JsonNode, tree::JsonTree},
    json_scan::{
        output::JsonOutput,
        raw::{last_member, string_body},
    },
};

use super::{
    DEEPSEEK_KERNEL_MAX_BYTES,
    common_request::{RequestFields, write_request},
    raw_projection::exact_object,
    request::{ProviderReasoning, reasoning_parameters, validated_user_id},
    request_policy::request_shape::{reasoning_shape, request_params},
};

enum ResponseFormat<'a> {
    Text,
    JsonObject,
    DegradedJsonObject,
    Unsupported(&'a str),
}

fn response_format(request: &str) -> ResponseFormat<'_> {
    let Some(kind) =
        last_member(request, "response_format").and_then(|format| last_member(format, "type"))
    else {
        return ResponseFormat::Text;
    };
    match string_body(kind) {
        None | Some("text") => ResponseFormat::Text,
        Some("json_object") => ResponseFormat::JsonObject,
        Some("json_schema" | "json" | "structured_output") => ResponseFormat::DegradedJsonObject,
        Some(_) => ResponseFormat::Unsupported(kind),
    }
}

fn string_node<'a>(tree: &JsonTree<'a>, index: usize) -> Option<&'a str> {
    let node = tree.nodes[index];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn input_model<'a>(tree: &JsonTree<'a>, request: usize) -> Option<&'a str> {
    let model = tree
        .field(request, &["model"])
        .and_then(|index| string_node(tree, index));
    let selected = model.or_else(|| {
        tree.field(0, &["adapter_model"])
            .and_then(|index| string_node(tree, index))
    });
    selected.filter(|model| !model.trim().is_empty())
}

fn write_continuation(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    request: &str,
) -> Result<(), KernelError> {
    let turn_state = tree
        .field(0, &["turn_state"])
        .and_then(|index| string_node(tree, index));
    let session_id = tree
        .field(0, &["session_id"])
        .and_then(|index| string_node(tree, index));
    let previous = last_member(request, "previous_response_id")
        .filter(|previous| string_body(previous).is_some());
    if turn_state.is_none() && session_id.is_none() && previous.is_none() {
        return output.append(b"null");
    }
    output.append(b"{")?;
    let start = output.position();
    for (key, value) in [
        ("x-codex-turn-state", turn_state),
        ("session_id", session_id),
    ] {
        if let Some(value) = value {
            output.separator(start)?;
            output.quoted(key)?;
            output.append(b":")?;
            output.quoted(value)?;
        }
    }
    if let Some(previous) = previous {
        output.separator(start)?;
        output.append(br#""previous_response_id":"#)?;
        output.append(previous.as_bytes())?;
    }
    output.append(b"}")
}

fn issue(tag: u64, detail: Option<&str>) -> Result<Vec<u8>, KernelError> {
    let mut output = JsonOutput::new(usize::MAX);
    output.append(br#"{"issue":"#)?;
    output.unsigned(tag)?;
    if let Some(detail) = detail {
        output.append(br#","detail":"#)?;
        output.append(detail.as_bytes())?;
    }
    let write = output.append(b"}");
    output.finish(write)
}

/// Plans a Responses-to-Chat request over a validated JSON tree and its original tokens.
/// The envelope carries the translated body, continuation metadata, or a stable rejection code.
pub fn deepseek_responses_request_transform(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Vec<u8>, KernelError> {
    if raw.len() > DEEPSEEK_KERNEL_MAX_BYTES * 2 + 1024 {
        return Err(KernelError::InvalidInput);
    }
    let tree = JsonTree::new(nodes, raw)?;
    let request = tree
        .field(0, &["request"])
        .filter(|&request| matches!(tree.nodes[request].kind, JsonKind::Object))
        .ok_or(KernelError::InvalidInput)?;
    let raw_request = tree.raw_value(request);
    if raw_request.len() > DEEPSEEK_KERNEL_MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let root = exact_object(Some(raw_request))?;
    let params = request_params(root)?;
    if params != 0 {
        return issue(9 + params as u64, None);
    }

    let mut user_id = None;
    if let Some(index) = tree.field(request, &["user_id", "user", "safety_identifier"]) {
        let Some(id) = string_node(&tree, index) else {
            return issue(3, None);
        };
        let Some(id) = validated_user_id(id) else {
            return issue(4, None);
        };
        user_id = (!id.is_empty()).then_some(id);
    }

    if last_member(root, "parallel_tool_calls") == Some("false") {
        return issue(1, None);
    }
    let format = response_format(root);
    if let ResponseFormat::Unsupported(detail) = format {
        return issue(2, Some(detail));
    }

    let (reasoning_tag, detail) = reasoning_shape(root)?;
    if (1..=4).contains(&reasoning_tag) {
        return issue(4 + reasoning_tag as u64, detail);
    }
    let mut reasoning = None;
    if reasoning_tag == 10 {
        let effort = tree
            .field(request, &["reasoning"])
            .and_then(|reasoning| tree.field(reasoning, &["effort"]))
            .or_else(|| tree.field(request, &["reasoning_effort"]));
        if let Some(index) = effort {
            let Some(parameters) = string_node(&tree, index).and_then(reasoning_parameters) else {
                return issue(9, None);
            };
            reasoning = Some(parameters.provider);
        }
    }
    let instructions = tree
        .field(request, &["instructions"])
        .and_then(|index| string_node(&tree, index))
        .filter(|text| !text.trim().is_empty());
    let mut output = JsonOutput::new(usize::MAX);
    output.append(br#"{"issue":0,"degraded":"#)?;
    output.append(if matches!(format, ResponseFormat::DegradedJsonObject) {
        b"true"
    } else {
        b"false"
    })?;
    output.append(br#","body":"#)?;
    write_request(
        &mut output,
        root,
        RequestFields {
            model: input_model(&tree, request),
            user_id,
            instructions,
            json_object: !matches!(format, ResponseFormat::Text),
            reasoning,
        },
    )?;
    output.append(br#","continuation":"#)?;
    write_continuation(&mut output, &tree, root)?;
    if matches!(reasoning, Some(ProviderReasoning::Enabled(_)))
        && let Some(choice) = tree.field(request, &["tool_choice"])
    {
        output.append(br#","omitted_tool_choice":"#)?;
        output.append(tree.raw_value(choice).as_bytes())?;
    }
    let write = output.append(b"}");
    output.finish(write)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deepseek_parsed_request_requires_a_string_effort_node() {
        let request = r#"{"reasoning_effort":"high"}"#;
        let raw = r#"{"request":{"reasoning_effort":"high"}}"#;
        let root = JsonNode {
            kind: JsonKind::Object,
            first_child: Some(1),
            next_sibling: None,
            parent: None,
            key: "",
            text: "",
            raw_start: 0,
            raw_length: raw.len(),
        };
        let effort = r#""high""#;
        let nodes = [
            root,
            JsonNode {
                first_child: Some(2),
                parent: Some(0),
                key: "request",
                raw_start: raw.find(request).unwrap(),
                raw_length: request.len(),
                ..root
            },
            JsonNode {
                kind: JsonKind::False,
                first_child: None,
                parent: Some(1),
                key: "reasoning_effort",
                text: "high",
                raw_start: raw.find(effort).unwrap(),
                raw_length: effort.len(),
                ..root
            },
        ];
        assert_eq!(
            deepseek_responses_request_transform(&nodes, raw).as_deref(),
            Ok(br#"{"issue":9}"#.as_slice())
        );
    }
}
