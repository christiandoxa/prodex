use std::fmt::{self, Write};

use super::{
    JsonKind, JsonOutput, JsonTree, array_children, comma_if_needed, field, first_choice, unsigned,
    write_output_text, write_response_prefix, write_usage_fields,
};
use crate::json::chat_tool_names::split_flat_namespace;

pub(super) fn write_response(output: &mut JsonOutput, tree: &JsonTree<'_>) -> fmt::Result {
    let context = Some(0);
    let response = tree.field(0, &["response"]);
    let response_id = tree
        .string_at(field(tree, response, &["id"]))
        .or_else(|| tree.string_at(field(tree, context, &["fallback_response_id"])))
        .ok_or(fmt::Error)?;
    let fallback_created =
        unsigned(tree, tree.field(0, &["fallback_created_at"])).ok_or(fmt::Error)?;
    let created = unsigned(tree, field(tree, response, &["created"])).unwrap_or(fallback_created);
    let model = tree
        .string_at(field(tree, response, &["model"]))
        .or_else(|| tree.string_at(field(tree, context, &["default_model"])))
        .ok_or(fmt::Error)?;
    write_response_prefix(output, response_id, created, model)?;

    let message = field(tree, first_choice(tree, response), &["message"]);
    let mut wrote = false;
    if let Some(content) = tree
        .string_at(field(tree, message, &["content"]))
        .filter(|text| !text.is_empty())
    {
        output.write_str(r#"{"type":"message","role":"assistant","content":["#)?;
        write_output_text(output, content)?;
        output.write_str("]}")?;
        wrote = true;
    }
    for plan in array_children(tree, tree.field(0, &["tool_plans"])) {
        comma_if_needed(output, &mut wrote)?;
        write_tool_plan(output, tree, plan)?;
    }
    output.write_char(']')?;

    if let Some(error) = tree.string_at(field(tree, context, &["tool_call_error"])) {
        output.write_str(
            r#","status":"failed","error":{"code":"invalid_tool_call_arguments","message":"#,
        )?;
        output.quoted(error)?;
        output.write_char('}')?;
    }
    if let Some(usage) = tree.field(0, &["usage"]) {
        write!(output, ",\"usage\":{}", tree.raw_value(usage))?;
    }
    if let Some(metadata) = tree.field(0, &["metadata"]) {
        let key = tree
            .string_at(field(tree, context, &["provider_metadata_key"]))
            .ok_or(fmt::Error)?;
        output.write_str(",\"metadata\":{")?;
        output.quoted(key)?;
        write!(output, ":{}}}", tree.raw_value(metadata))?;
    }
    output.write_char('}')
}

fn write_tool_plan(output: &mut JsonOutput, tree: &JsonTree<'_>, plan: usize) -> fmt::Result {
    let get = |key| {
        tree.string_at(field(tree, Some(plan), &[key]))
            .ok_or(fmt::Error)
    };
    let kind = get("kind")?;
    let call_id = get("call_id")?;
    match kind {
        "tool_search" => {
            let arguments = get("arguments")?;
            output.write_str(r#"{"type":"tool_search_call","call_id":"#)?;
            output.quoted(call_id)?;
            write!(
                output,
                ",\"execution\":\"client\",\"arguments\":{arguments}}}"
            )
        }
        "apply_patch" => {
            let name = get("name")?;
            let input = get("input")?;
            output.write_str(r#"{"type":"custom_tool_call","call_id":"#)?;
            output.quoted(call_id)?;
            output.write_str(r#","name":"#)?;
            output.quoted(name)?;
            output.write_str(r#","input":"#)?;
            output.quoted(input)?;
            output.write_char('}')
        }
        "function" => {
            let flat_name = get("name")?;
            let arguments = get("arguments")?;
            let (namespace, name) = split_flat_namespace(flat_name)
                .map_or((None, flat_name), |(namespace, name)| {
                    (Some(namespace), name)
                });

            output.write_str(r#"{"type":"function_call","call_id":"#)?;
            output.quoted(call_id)?;
            output.write_str(r#","name":"#)?;
            output.quoted(name)?;
            output.write_str(r#","arguments":"#)?;
            output.quoted(arguments)?;
            if let Some(namespace) = namespace {
                output.write_str(r#","namespace":"#)?;
                output.quoted(namespace)?;
            }
            if let Some(signature) = tree.string_at(field(tree, Some(plan), &["thought_signature"]))
            {
                output.write_str(r#","gemini_thought_signature":"#)?;
                output.quoted(signature)?;
            }
            output.write_char('}')
        }
        _ => Err(fmt::Error),
    }
}

pub(super) fn write_metadata(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    response: usize,
) -> fmt::Result {
    let response = Some(response);
    let choice = first_choice(tree, response);
    let message = field(tree, choice, &["message"]);
    output.write_char('{')?;
    let mut wrote = false;
    for (key, parent) in [
        ("logprobs", choice),
        ("reasoning_content", message),
        ("refusal", message),
        ("annotations", message),
        ("finish_reason", choice),
        ("system_fingerprint", response),
    ] {
        let Some(index) = field(tree, parent, &[key]) else {
            continue;
        };
        let node = &tree.nodes[index];
        let retain = match key {
            "logprobs" => !matches!(node.kind, JsonKind::Null),
            "annotations" => matches!(node.kind, JsonKind::Array) && node.first_child.is_some(),
            "finish_reason" => matches!(node.kind, JsonKind::String),
            _ => matches!(node.kind, JsonKind::String) && !node.text.is_empty(),
        };
        if retain {
            comma_if_needed(output, &mut wrote)?;
            write!(output, "\"{key}\":{}", tree.raw_value(index))?;
        }
    }
    output.write_char('}')
}

pub(super) fn write_usage(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    usage: usize,
    key: &str,
) -> fmt::Result {
    let count = |name| unsigned(tree, tree.field(usage, &[name]));
    let input = count("prompt_tokens").unwrap_or(0);
    let generated = count("completion_tokens").unwrap_or(0);
    let total = count("total_tokens").unwrap_or_else(|| input.saturating_add(generated));
    let hits = count("prompt_cache_hit_tokens");
    let misses = count("prompt_cache_miss_tokens");
    let details = tree.field(usage, &["completion_tokens_details"]);
    let reasoning = unsigned(tree, field(tree, details, &["reasoning_tokens"]));

    write_usage_fields(output, input, generated, total)?;
    if let Some(hits) = hits {
        write!(
            output,
            ",\"input_tokens_details\":{{\"cached_tokens\":{hits}}}"
        )?;
    }
    if let Some(reasoning) = reasoning {
        write!(
            output,
            ",\"output_tokens_details\":{{\"reasoning_tokens\":{reasoning}}}"
        )?;
    }
    if hits.is_some() || misses.is_some() {
        output.write_str(",\"metadata\":{")?;
        output.quoted(key)?;
        let hits = hits.unwrap_or(0);
        let misses = misses.unwrap_or(0);
        write!(
            output,
            ":{{\"prompt_cache_hit_tokens\":{hits},\"prompt_cache_miss_tokens\":{misses}}}}}"
        )?;
    }
    output.write_char('}')
}
