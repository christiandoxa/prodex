use super::truncation::CompactText;
use crate::KernelError;

const MAX_RECENT_ITEMS: usize = 24;

pub fn format_gemini_local_compact_summary(
    model: Option<&str>,
    snippets: &[String],
    original_input_count: usize,
    max_bytes: usize,
) -> Result<String, KernelError> {
    let original_input_count = i64::try_from(original_input_count)
        .map_err(|_| KernelError::InvalidInput)?
        .to_string();
    let recent = &snippets[snippets.len().saturating_sub(MAX_RECENT_ITEMS)..];
    let retained_count = recent.len().to_string();
    let model = model
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .unwrap_or("unknown");

    let mut output = CompactText::new(max_bytes)?;
    output.append(&[
        "Local Prodex compact fallback summary.\n\nModel: ",
        model,
        "\nOriginal input items: ",
        &original_input_count,
        "\nRetained recent items: ",
        &retained_count,
        "\n\nRecent conversation and tool state:\n",
    ])?;
    if recent.is_empty() {
        output.append(&["- No parseable recent message or tool content was found.\n"])?;
    }
    for snippet in recent {
        if output.is_truncated() {
            break;
        }
        let mut lines = snippet.split('\n');
        output.append(&["- ", lines.next().unwrap_or_default()])?;
        for line in lines {
            if output.is_truncated() {
                break;
            }
            output.append(&["\n  ", line])?;
        }
        output.append(&["\n"])?;
    }
    output.finish()
}

pub fn plan_gemini_semantic_compact_indices(
    item_types: &[Option<&str>],
    roles: &[Option<&str>],
) -> Result<(Option<usize>, Option<usize>), KernelError> {
    if item_types.len() != roles.len() {
        return Err(KernelError::InvalidInput);
    }
    let active_user = item_types
        .iter()
        .zip(roles)
        .rposition(|(&item_type, &role)| item_type == Some("message") && role == Some("user"));
    let latest_tool = active_user.and_then(|index| {
        let start = index + 1;
        item_types[start..]
            .iter()
            .rposition(|item_type| {
                matches!(
                    item_type,
                    Some(
                        "function_call_output"
                            | "custom_tool_call_output"
                            | "local_shell_call_output"
                    )
                )
            })
            .map(|offset| start + offset)
    });
    Ok((active_user, latest_tool))
}

pub fn format_gemini_semantic_continuation_summary(
    semantic_summary: &str,
    active_user: Option<&str>,
    latest_tool: Option<&str>,
    max_bytes: usize,
) -> Result<String, KernelError> {
    let mut output = CompactText::new(max_bytes)?;
    if let Some(request) = active_user.map(str::trim).filter(|text| !text.is_empty()) {
        output.append(&[
            "Active user request that must still be completed:\n",
            request,
            "\n\n",
        ])?;
    }
    if let Some(result) = latest_tool.map(str::trim).filter(|text| !text.is_empty()) {
        output.append(&[
            "Latest tool result after the active request:\n",
            result,
            "\n\n",
        ])?;
    }
    output.append(&[
        "Semantic continuation summary:\n",
        semantic_summary.trim(),
        "\n\nContinue the active user request. Do not merely acknowledge repository, optimizer, or environment instructions.",
    ])?;
    output.finish()
}
