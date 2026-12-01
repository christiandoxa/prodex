use super::{JsonKind, JsonTree, field_text, text};
use crate::json::tree::unsigned;

pub(super) fn shape_issue(tree: &JsonTree<'_>) -> Option<&'static str> {
    if !matches!(tree.nodes[0].kind, JsonKind::Object) {
        return Some(" request body must be a JSON object");
    }
    if let Some(index) = tree.field(0, &["model"]) {
        match text(tree, Some(index)) {
            None => return Some(" model must be a string"),
            Some(model) if model.trim().is_empty() => return Some(" model must not be empty"),
            Some(_) => {}
        }
    }
    if tree
        .field(0, &["stream"])
        .is_some_and(|index| !matches!(tree.nodes[index].kind, JsonKind::False | JsonKind::True))
    {
        return Some(" stream must be a boolean");
    }
    for (field, issue) in [
        ("instructions", " instructions must be a string"),
        (
            "previous_response_id",
            " previous_response_id must be a string",
        ),
    ] {
        if tree
            .field(0, &[field])
            .is_some_and(|index| !matches!(tree.nodes[index].kind, JsonKind::String))
        {
            return Some(issue);
        }
    }
    None
}

pub(super) fn mapping_issue(tree: &JsonTree<'_>, request: usize) -> Option<&'static str> {
    let field = |keys: &[&str]| tree.field(request, keys);
    for (key, issue) in [
        (
            "messages",
            " Responses chat-compat expects Responses input, not raw chat-completions messages",
        ),
        (
            "response_format",
            " Responses chat-compat does not translate response_format controls",
        ),
        (
            "reasoning",
            " Responses chat-compat does not map Responses reasoning controls",
        ),
        (
            "previous_response_id",
            " Responses chat-compat does not map previous_response_id continuation state",
        ),
    ] {
        if field(&[key]).is_some() {
            return Some(issue);
        }
    }
    if field(&["text"])
        .and_then(|index| tree.field(index, &["format"]))
        .is_some()
    {
        return Some(" Responses chat-compat does not translate text.format controls");
    }
    if unsigned(tree, field(&["n"])).is_some_and(|count| count > 1) {
        return Some(
            " Responses chat-compat returns only the first choice and does not support n>1",
        );
    }
    for (key, issue) in [
        (
            "metadata",
            " Responses chat-compat does not translate request metadata",
        ),
        (
            "safety_identifier",
            " Responses chat-compat does not translate safety_identifier",
        ),
        (
            "web_search_options",
            " Responses chat-compat does not translate web_search_options",
        ),
    ] {
        if field(&[key]).is_some() {
            return Some(issue);
        }
    }
    if let Some(tools) = field(&["tools"])
        && matches!(tree.nodes[tools].kind, JsonKind::Array)
        && tree
            .children(tools)
            .any(|tool| field_text(tree, tool, &["type"]) != Some("function"))
    {
        return Some(" Responses chat-compat only forwards function tools");
    }
    if let Some(choice) = field(&["tool_choice"])
        && !matches!(text(tree, Some(choice)), Some("auto" | "none" | "required"))
        && field_text(tree, choice, &["type"]) != Some("function")
    {
        return Some(" Responses chat-compat only forwards function tool_choice controls");
    }
    if field(&["parallel_tool_calls"])
        .is_some_and(|index| matches!(tree.nodes[index].kind, JsonKind::False))
    {
        return Some(
            " Responses chat-compat does not prove a compatible parallel_tool_calls=false control",
        );
    }
    if field(&["logprobs", "top_logprobs"]).is_some() {
        return Some(" Responses chat-compat does not translate logprobs controls");
    }
    if field(&["stop_sequences"]).is_some() {
        return Some(" Responses chat-compat does not translate stop_sequences");
    }
    if let Some(input) = field(&["input"]) {
        if input_has_issue(tree, input, InputIssue::CustomTool) {
            return Some(
                " Responses chat-compat only translates message/function-call history items",
            );
        }
        if input_has_issue(tree, input, InputIssue::NonText) {
            return Some(" Responses chat-compat currently translates only text input content");
        }
    }
    None
}

#[derive(Clone, Copy)]
enum InputIssue {
    CustomTool,
    NonText,
}

fn input_has_issue(tree: &JsonTree<'_>, root: usize, issue: InputIssue) -> bool {
    let mut cursor = root;
    loop {
        let node = &tree.nodes[cursor];
        let child = match node.kind {
            JsonKind::Array => node.first_child,
            JsonKind::Object => {
                let kind = field_text(tree, cursor, &["type"]);
                let content = tree.field(cursor, &["content"]);
                match issue {
                    InputIssue::CustomTool => {
                        if matches!(kind, Some("custom_tool_call" | "tool_search_call")) {
                            return true;
                        }
                        content
                    }
                    InputIssue::NonText => {
                        if kind.is_some_and(|kind| {
                            !matches!(
                                kind,
                                "message"
                                    | "input_text"
                                    | "output_text"
                                    | "function_call"
                                    | "function_call_output"
                            ) && (tree.field(cursor, &["text"]).is_some()
                                || content.is_some()
                                || matches!(kind, "input_image" | "input_audio"))
                        }) || content.is_some_and(|index| content_has_non_text(tree, index))
                        {
                            return true;
                        }
                        None
                    }
                }
            }
            _ => None,
        };
        if let Some(child) = child {
            cursor = child;
            continue;
        }
        // Only arrays visit siblings. Objects inspect their first content field.
        loop {
            if cursor == root {
                return false;
            }
            let node = &tree.nodes[cursor];
            let Some(parent) = node.parent else {
                return false;
            };
            if matches!(tree.nodes[parent].kind, JsonKind::Array)
                && let Some(sibling) = node.next_sibling
            {
                cursor = sibling;
                break;
            }
            cursor = parent;
        }
    }
}

fn content_has_non_text(tree: &JsonTree<'_>, content: usize) -> bool {
    let non_text = |index: usize| {
        matches!(tree.nodes[index].kind, JsonKind::Object)
            && !matches!(
                field_text(tree, index, &["type"]),
                Some("input_text" | "output_text" | "text")
            )
    };
    if matches!(tree.nodes[content].kind, JsonKind::Array) {
        tree.children(content).any(non_text)
    } else {
        non_text(content)
    }
}
