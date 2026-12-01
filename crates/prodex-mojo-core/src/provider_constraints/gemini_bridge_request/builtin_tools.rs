use super::GEMINI_BRIDGE_REQUEST_MAX_BYTES;
use crate::MojoError;
use crate::json_scan::{
    raw::{array_spans, last_member_span, object_spans},
    scan_value, skip_whitespace,
};

fn builtin_tool(tool: &[u8]) -> Result<bool, MojoError> {
    if !tool.starts_with(b"{") {
        return Ok(false);
    }
    let mut tool_type = None;
    for member in object_spans(tool, 0)? {
        let (key, value) = member?;
        match &tool[key] {
            b"\"type\"" => tool_type = Some(&tool[value]),
            b"\"computerUse\"" | b"\"codeExecution\"" | b"\"urlContext\"" => return Ok(true),
            _ => {}
        }
    }
    let Some(kind) = tool_type
        .and_then(|value| value.strip_prefix(b"\""))
        .and_then(|value| value.strip_suffix(b"\""))
    else {
        return Ok(false);
    };
    let exact: &[&[u8]] = &[
        b"web_search",
        b"web_search_preview",
        b"code_interpreter",
        b"code_execution",
        b"codeExecution",
        b"computer",
        b"computer_use",
        b"computerUse",
        b"computer_use_preview",
        b"web_fetch",
        b"url_context",
        b"urlContext",
        b"web_fetch_preview",
    ];
    let prefixes: &[&[u8]] = &[b"web_search_preview_", b"computer_", b"web_fetch_preview_"];
    Ok(exact.iter().any(|value| kind.eq_ignore_ascii_case(value))
        || prefixes.iter().any(|prefix| kind.starts_with(prefix)))
}

/// Classify the selected tools array in its original item order.
pub fn gemini_builtin_tool_positions(
    request: &[u8],
    expected_count: usize,
) -> Result<Vec<usize>, MojoError> {
    if request.len() > GEMINI_BRIDGE_REQUEST_MAX_BYTES {
        return Err(MojoError::InvalidInput);
    }
    let request = skip_whitespace(request);
    let tail = scan_value(request, 0).ok_or(MojoError::InvalidInput)?;
    if !skip_whitespace(tail).is_empty() {
        return Err(MojoError::InvalidInput);
    }
    let root = &request[..request.len() - tail.len()];
    let tools = &root[last_member_span(root, b"tools").ok_or(MojoError::InvalidInput)?];
    let mut count = 0;
    let mut positions = Vec::new();
    for span in array_spans(tools, 0)? {
        let tool = &tools[span?];
        if count == expected_count {
            return Err(MojoError::Capacity);
        }
        if builtin_tool(tool)? {
            positions.push(count);
        }
        count += 1;
    }
    if count != expected_count {
        return Err(MojoError::InvalidOutput);
    }
    Ok(positions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_tool_batch_keeps_last_duplicates_and_structural_bytes() {
        let body = br#"{"tools":[],"tools":[{"type":"other","type":"web_search"},
            {"type":"WEB_SEARCH_PREVIEW_2099"},{"type":"WEB_SEARCH_PREVIEW"},
            {"urlContext":null},{"type":"web_search_preview_x"}]}"#;
        assert_eq!(gemini_builtin_tool_positions(body, 5), Ok(vec![0, 2, 3, 4]));
        assert_eq!(
            gemini_builtin_tool_positions(
                b"{\"tools\":[{\"ignored\":\"\xff\",\"type\":\"web_search\"}]}",
                1
            ),
            Ok(vec![0])
        );
        assert_eq!(
            gemini_builtin_tool_positions(br#"{"tools":[],"tools":false}"#, 0),
            Err(MojoError::InvalidInput)
        );
    }
}
