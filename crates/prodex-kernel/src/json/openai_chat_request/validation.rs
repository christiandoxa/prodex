use super::{JsonKind, JsonTree};
use crate::json::openai_mapping_issue::MappingIssue;
use crate::json::tree::unsigned;

pub(super) fn shape_issue(tree: &JsonTree<'_>) -> Option<&'static str> {
    if !matches!(tree.nodes[0].kind, JsonKind::Object) {
        return Some(" request body must be a JSON object");
    }
    if let Some(index) = tree.field(0, &["model"]) {
        match tree.string_at(Some(index)) {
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
        ("messages", MappingIssue::Messages.reason()),
        ("response_format", MappingIssue::ResponseFormat.reason()),
        ("reasoning", MappingIssue::Reasoning.reason()),
        (
            "previous_response_id",
            MappingIssue::PreviousResponse.reason(),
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
        return Some(MappingIssue::TextFormat.reason());
    }
    if unsigned(tree, field(&["n"])).is_some_and(|count| count > 1) {
        return Some(MappingIssue::MultipleChoices.reason());
    }
    for (key, issue) in [
        ("metadata", MappingIssue::Metadata.reason()),
        ("safety_identifier", MappingIssue::SafetyIdentifier.reason()),
        (
            "web_search_options",
            MappingIssue::WebSearchOptions.reason(),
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
            .any(|tool| tree.string_field(tool, &["type"]) != Some("function"))
    {
        return Some(MappingIssue::NonFunctionTools.reason());
    }
    if let Some(choice) = field(&["tool_choice"])
        && !matches!(
            tree.string_at(Some(choice)),
            Some("auto" | "none" | "required")
        )
        && tree.string_field(choice, &["type"]) != Some("function")
    {
        return Some(MappingIssue::ToolChoice.reason());
    }
    if field(&["parallel_tool_calls"])
        .is_some_and(|index| matches!(tree.nodes[index].kind, JsonKind::False))
    {
        return Some(MappingIssue::ParallelToolsDisabled.reason());
    }
    if field(&["logprobs", "top_logprobs"]).is_some() {
        return Some(MappingIssue::Logprobs.reason());
    }
    if field(&["stop_sequences"]).is_some() {
        return Some(MappingIssue::StopSequences.reason());
    }
    if let Some(input) = field(&["input"]) {
        if input_has_issue(tree, input, InputIssue::CustomTool) {
            return Some(MappingIssue::InputCustomTool.reason());
        }
        if input_has_issue(tree, input, InputIssue::NonText) {
            return Some(MappingIssue::InputNonText.reason());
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
                let kind = tree.string_field(cursor, &["type"]);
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
                tree.string_field(index, &["type"]),
                Some("input_text" | "output_text" | "text")
            )
    };
    if matches!(tree.nodes[content].kind, JsonKind::Array) {
        tree.children(content).any(non_text)
    } else {
        non_text(content)
    }
}
