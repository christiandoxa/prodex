use super::tree::{JsonOutput, JsonTree, unsigned};
use super::{JsonKind, JsonNode};
use crate::KernelError;
use std::fmt::{self, Write};

const PROVIDER_INSTRUCTIONS: &str = concat!(
    "You are Codex, a coding agent. You and the user share the same workspace.\n\n",
    "Focus on the user's software task. Inspect the codebase before changing behavior, make narrow edits, preserve user changes, and verify with relevant tests or commands when feasible.\n\n",
    "Use tools deliberately. For shell work, prefer fast focused commands. For file edits, keep changes minimal and explain non-obvious logic in short comments only when useful.",
);

fn raw_string_at<'a>(tree: &JsonTree<'a>, index: Option<usize>) -> Option<&'a str> {
    let index = index?;
    matches!(tree.nodes[index].kind, JsonKind::String).then(|| tree.raw_value(index))
}

fn catalog_unsigned(tree: &JsonTree<'_>, index: Option<usize>) -> Option<u64> {
    let index = index?;
    unsigned(tree, Some(index)).filter(|&value| value > 0 || tree.raw_value(index) == "0")
}

fn local_chat(model: &str) -> bool {
    matches!(model, "offrail-27b" | "bonsai-2-27b")
}

/// Whether a known local launcher model needs the Chat Completions tool adapter.
pub fn local_model_uses_chat_completions(model: &str) -> Result<bool, KernelError> {
    Ok(local_chat(model))
}

/// Local Responses models that use NInfer's function-only tool and replay formats.
pub fn local_model_uses_ninfer_responses(model: &str) -> bool {
    matches!(
        model,
        "qwen4-35b-a3b" | "qwen4-heretic-ud-iq3-s-v2" | "qwen4-unbound-encode-2bit"
    )
}

fn reasoning_description(effort: &str) -> Option<&'static str> {
    Some(match effort {
        "none" => "No reasoning effort",
        "minimal" => "Minimal reasoning effort",
        "low" => "Low reasoning effort",
        "medium" => "Medium reasoning effort",
        "high" => "High reasoning effort",
        "xhigh" => "Extra-high reasoning effort",
        "max" => "Max reasoning effort",
        "ultra" => "Ultra reasoning effort",
        _ => return None,
    })
}

fn reasoning_levels<'a>(
    tree: &JsonTree<'a>,
    local: bool,
) -> Result<(Option<&'a str>, Option<usize>), KernelError> {
    if local {
        return Ok((None, None));
    }
    let default = tree
        .field(0, &["default_reasoning_effort"])
        .ok_or(KernelError::InvalidInput)?;
    let default = match &tree.nodes[default] {
        JsonNode {
            kind: JsonKind::Null,
            ..
        }
        | JsonNode {
            kind: JsonKind::String,
            text: "unknown",
            ..
        } => None,
        JsonNode {
            kind: JsonKind::String,
            text,
            ..
        } if reasoning_description(text).is_some() => Some(tree.raw_value(default)),
        _ => return Err(KernelError::InvalidInput),
    };
    let efforts = tree
        .field(0, &["supported_reasoning_efforts"])
        .ok_or(KernelError::InvalidInput)?;
    match tree.nodes[efforts].kind {
        JsonKind::Null => Ok((default, None)),
        JsonKind::Array
            if tree.children(efforts).all(|index| {
                tree.string_at(Some(index)).is_some_and(|value| {
                    value == "unknown" || reasoning_description(value).is_some()
                })
            }) =>
        {
            Ok((default, Some(efforts)))
        }
        _ => Err(KernelError::InvalidInput),
    }
}

fn write_levels<'a>(
    output: &mut JsonOutput,
    levels: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> fmt::Result {
    for (index, (effort, description)) in levels.into_iter().enumerate() {
        if index > 0 {
            output.write_char(',')?;
        }
        output.write_str(r#"{"effort":"#)?;
        output.quoted(effort)?;
        output.write_str(r#","description":"#)?;
        output.quoted(description)?;
        output.write_char('}')?;
    }
    Ok(())
}

fn write_reasoning(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    provider: &str,
    is_local_chat: bool,
    default: Option<&str>,
    efforts: Option<usize>,
) -> fmt::Result {
    let has_metadata = efforts.is_some_and(|index| tree.children(index).next().is_some());
    let provider_default = !has_metadata && matches!(provider, "deepseek" | "gemini");
    let default = if is_local_chat {
        r#""medium""#
    } else if provider_default {
        r#""high""#
    } else {
        default.unwrap_or(r#""high""#)
    };
    write!(
        output,
        r#","default_reasoning_level":{default},"supported_reasoning_levels":["#
    )?;
    match (provider, provider_default, is_local_chat, efforts) {
        (_, _, true, _) => write_levels(
            output,
            [
                ("low", "Low reasoning effort"),
                ("medium", "Medium reasoning effort"),
                ("xhigh", "Extra-high reasoning effort"),
            ],
        ),
        ("deepseek", true, _, _) => write_levels(
            output,
            [
                ("low", "DeepSeek low reasoning effort"),
                ("medium", "DeepSeek medium reasoning effort"),
                ("high", "DeepSeek high reasoning effort"),
                ("xhigh", "DeepSeek max reasoning effort"),
            ],
        ),
        ("gemini", true, _, _) => write_levels(
            output,
            [
                ("minimal", "Disable Gemini thinking budget where supported"),
                ("low", "Small Gemini thinking budget"),
                ("medium", "Default Gemini thinking budget"),
                ("high", "High Gemini thinking budget"),
                ("xhigh", "Maximum Gemini thinking effort"),
            ],
        ),
        (_, _, _, Some(efforts)) => write_levels(
            output,
            tree.children(efforts).filter_map(|index| {
                let effort = tree.string_at(Some(index))?;
                Some((effort, reasoning_description(effort)?))
            }),
        ),
        _ => write_levels(
            output,
            [
                ("low", "Low reasoning effort"),
                ("medium", "Medium reasoning effort"),
                ("high", "High reasoning effort"),
                (
                    "xhigh",
                    if provider == "local" {
                        "Max reasoning effort"
                    } else {
                        "Extra-high reasoning effort"
                    },
                ),
            ],
        ),
    }
}

/// Render the runtime model schema from typed provider and model observations.
pub fn runtime_model_catalog_json(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<Vec<u8>, KernelError> {
    if raw.is_empty() {
        return Err(KernelError::InvalidInput);
    }
    let tree = JsonTree::new(nodes, raw)?;
    let provider = tree
        .string_field(0, &["provider"])
        .ok_or(KernelError::InvalidInput)?;
    let capable = matches!(provider, "gemini" | "anthropic" | "copilot");
    if !capable && !matches!(provider, "deepseek" | "kiro" | "local") {
        return Err(KernelError::InvalidInput);
    }
    let local = provider == "local";
    let slug_node = tree.field(0, &["slug"]);
    let slug = raw_string_at(&tree, slug_node).ok_or(KernelError::InvalidInput)?;
    let is_local_chat = local && tree.string_at(slug_node).is_some_and(local_chat);
    let local_ninfer_qwen4 = local
        && tree
            .string_at(slug_node)
            .is_some_and(local_model_uses_ninfer_responses);
    let raw_string =
        |key| raw_string_at(&tree, tree.field(0, &[key])).ok_or(KernelError::InvalidInput);
    let raw_number = |key| {
        let index = tree.field(0, &[key]).ok_or(KernelError::InvalidInput)?;
        catalog_unsigned(&tree, Some(index)).ok_or(KernelError::InvalidInput)?;
        Ok::<_, KernelError>(tree.raw_value(index))
    };
    let (display, description, priority) = if local {
        (
            slug,
            r#""Local OpenAI-compatible model routed through Prodex.""#,
            "1",
        )
    } else {
        (
            raw_string("display_name")?,
            raw_string("description")?,
            raw_number("priority")?,
        )
    };
    let context = raw_number("context_window")?;
    let compact = raw_number("auto_compact_token_limit")?;
    let (default, efforts) = reasoning_levels(&tree, local)?;
    let instructions = if matches!(provider, "deepseek" | "gemini") {
        PROVIDER_INSTRUCTIONS
    } else {
        ""
    };
    let mut output = JsonOutput::default();
    let render = |output: &mut JsonOutput| -> fmt::Result {
        write!(
            output,
            r#"{{"slug":{slug},"display_name":{display},"description":{description}"#
        )?;
        write_reasoning(output, &tree, provider, is_local_chat, default, efforts)?;
        write!(
            output,
            concat!(
                r#"],"shell_type":"shell_command","visibility":"list","supported_in_api":true,"priority":{}"#,
                r#","additional_speed_tiers":[],"service_tiers":[],"default_service_tier":null,"#,
                r#""availability_nux":null,"upgrade":null,"base_instructions":"#,
            ),
            priority
        )?;
        output.quoted(instructions)?;
        write!(
            output,
            concat!(
                r#","supports_reasoning_summaries":{},"supports_reasoning_summary_parameter":{},"#,
                r#""default_reasoning_summary":"none","support_verbosity":false,"default_verbosity":null,"#,
                r#""apply_patch_tool_type":{},"web_search_tool_type":"text","#,
                r#""truncation_policy":{{"mode":"tokens","limit":10000}},"supports_parallel_tool_calls":true,"#,
                r#""supports_image_detail_original":false,"context_window":{},"max_context_window":{},"#,
                r#""auto_compact_token_limit":{},"effective_context_window_percent":95,"experimental_supported_tools":[],"#,
                r#""input_modalities":{},"supports_search_tool":{}}}"#,
            ),
            capable,
            capable,
            if local_ninfer_qwen4 {
                "null"
            } else {
                r#""freeform""#
            },
            context,
            context,
            compact,
            if capable {
                r#"["text","image"]"#
            } else {
                r#"["text"]"#
            },
            !is_local_chat && !local_ninfer_qwen4 && (local || capable),
        )
    };
    render(&mut output).map_err(|_| KernelError::Capacity)?;
    Ok(output.into_bytes())
}

fn projected_context(tree: &JsonTree<'_>, model: usize) -> Option<u64> {
    let prompt = tree.field(model, &["max_prompt_tokens"]).or_else(|| {
        let capabilities = tree.field(model, &["capabilities"])?;
        let limits = tree.field(capabilities, &["limits"])?;
        tree.field(limits, &["max_prompt_tokens"])
    });
    if let Some(context) = unsigned(tree, prompt).filter(|&context| context > 1) {
        return Some(context);
    }
    // Explicit zero and one suppress the context alias before the final bound.
    catalog_unsigned(tree, tree.field(model, &["context_window_tokens"]))
        .or_else(|| unsigned(tree, tree.field(model, &["context_window"])))
        .filter(|&context| context > 1)
}

/// Project stored runtime model fields while enforcing the raw entry limit.
pub fn runtime_dynamic_catalog_json(
    nodes: &[JsonNode<'_>],
    raw: &str,
    max_entries: usize,
) -> Result<Vec<u8>, KernelError> {
    if raw.is_empty() || i64::try_from(max_entries).is_err() {
        return Err(KernelError::InvalidInput);
    }
    let tree = JsonTree::new(nodes, raw)?;
    let mut output = JsonOutput::default();
    let Some(models) = tree
        .field(0, &["models"])
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Array))
    else {
        output
            .write_str(r#"{"Err":"provider model catalog is missing models array"}"#)
            .map_err(|_| KernelError::Capacity)?;
        return Ok(output.into_bytes());
    };
    let models = tree.children(models);
    if models.clone().nth(max_entries).is_some() {
        write!(
            output,
            r#"{{"Err":"provider model catalog exceeds the hard limit of {max_entries} entries"}}"#
        )
        .map_err(|_| KernelError::Capacity)?;
        return Ok(output.into_bytes());
    }
    let render = |output: &mut JsonOutput| -> fmt::Result {
        output.write_str(r#"{"Ok":["#)?;
        let entries = models.filter_map(|model| {
            let id = tree.string_field(model, &["id", "slug", "model"])?.trim();
            (!id.is_empty()).then_some((model, id))
        });
        for (index, (model, id)) in entries.enumerate() {
            if index > 0 {
                output.write_char(',')?;
            }
            output.write_str(r#"{"slug":"#)?;
            output.quoted(id)?;
            let name =
                raw_string_at(&tree, tree.field(model, &["name", "model_name"])).unwrap_or("null");
            let description =
                raw_string_at(&tree, tree.field(model, &["description"])).unwrap_or("null");
            write!(
                output,
                r#","display_name":{name},"description":{description},"context_window":"#
            )?;
            match projected_context(&tree, model) {
                Some(context) => write!(output, "{context}")?,
                None => output.write_str("null")?,
            }
            output.write_char('}')?;
        }
        output.write_str("]}")
    };
    render(&mut output).map_err(|_| KernelError::Capacity)?;
    Ok(output.into_bytes())
}

#[cfg(test)]
#[path = "runtime_catalog_tests.rs"]
mod tests;
