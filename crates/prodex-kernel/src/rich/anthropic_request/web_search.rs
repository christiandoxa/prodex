use crate::KernelError;
use crate::json_scan::output::JsonOutput;

use super::{AnthropicRequestKernelInput, raw};

pub(super) fn write_call(
    output: &mut JsonOutput,
    input: AnthropicRequestKernelInput<'_>,
) -> Result<(), KernelError> {
    let id = input
        .id
        .filter(|id| !id.is_empty())
        .ok_or(KernelError::InvalidInput)?;
    let queries = input.queries.filter(|queries| !queries.is_empty());
    let content = input.content.unwrap_or_default();
    let status = match input.choice_kind {
        0 => r#""completed""#,
        1 => r#""in_progress""#,
        _ => return Err(KernelError::InvalidInput),
    };
    if queries.is_none() && !input.stream && content.len() < 2 {
        return Err(KernelError::InvalidInput);
    }
    write_item_start(output, id, status)?;
    if let Some(queries) = queries {
        output.append(queries.as_bytes())?;
    } else if input.stream {
        write_queries(output, input.input.unwrap_or_default(), true)?;
    } else {
        write_block_queries(output, content)?;
    }
    output.append(br#","sources":"#)?;
    let sources = input
        .blocks
        .filter(|sources| !sources.is_empty())
        .unwrap_or("[]");
    output.append(sources.as_bytes())?;
    output.append(b"}}")
}

pub(super) fn write_item_start(
    output: &mut JsonOutput,
    id: &str,
    status: &str,
) -> Result<(), KernelError> {
    output.append(br#"{"type":"web_search_call","id":"#)?;
    output.append(id.as_bytes())?;
    output.append(br#","status":"#)?;
    output.append(status.as_bytes())?;
    output.append(br#","action":{"type":"search","queries":"#)
}

pub(super) fn write_block_queries(output: &mut JsonOutput, block: &str) -> Result<(), KernelError> {
    write_queries(
        output,
        raw::field(block, r#""input""#).unwrap_or_default(),
        false,
    )
}

fn write_queries(
    output: &mut JsonOutput,
    input: &str,
    keep_non_strings: bool,
) -> Result<(), KernelError> {
    output.append(b"[")?;
    let start = output.position();
    if let Some(query) = raw::field(input, r#""query""#).filter(|query| raw::is_string(query)) {
        output.append(query.as_bytes())?;
    } else if let Some(queries) = raw::field(input, r#""queries""#).and_then(raw::items) {
        for query in queries {
            let query = query?;
            if keep_non_strings || raw::is_string(query) {
                output.separator(start)?;
                output.append(query.as_bytes())?;
            }
        }
    }
    output.append(b"]")
}

pub(super) fn write_sources(output: &mut JsonOutput, result: &str) -> Result<(), KernelError> {
    output.append(b"[")?;
    let start = output.position();
    if let Some(sources) = raw::field(result, r#""content""#).and_then(raw::items) {
        for source in sources {
            let source = source?;
            let Some(url) = raw::field(source, r#""url""#).filter(|url| raw::is_string(url)) else {
                continue;
            };
            output.separator(start)?;
            output.append(br#"{"type":"url","url":"#)?;
            output.append(url.as_bytes())?;
            if let Some(title) =
                raw::field(source, r#""title""#).filter(|title| raw::is_string(title))
            {
                output.append(br#","title":"#)?;
                output.append(title.as_bytes())?;
            }
            output.append(b"}")?;
        }
    }
    output.append(b"]")
}

pub(super) fn write_with_sources(
    output: &mut JsonOutput,
    item: &str,
    result: &str,
) -> Result<(), KernelError> {
    let id = raw::field(item, r#""id""#).filter(|id| raw::is_string(id));
    let status = raw::field(item, r#""status""#).filter(|status| raw::is_string(status));
    let queries =
        raw::field(item, r#""action""#).and_then(|action| raw::field(action, r#""queries""#));
    let (Some(id), Some(status), Some(queries)) = (id, status, queries) else {
        return output.append(item.as_bytes());
    };
    write_item_start(output, id, status)?;
    output.append(queries.as_bytes())?;
    output.append(br#","sources":"#)?;
    write_sources(output, result)?;
    output.append(b"}}")
}

pub(super) fn write_result(
    output: &mut JsonOutput,
    input: AnthropicRequestKernelInput<'_>,
) -> Result<(), KernelError> {
    let result = input
        .content
        .filter(|result| !result.is_empty())
        .ok_or(KernelError::InvalidInput)?;
    match input.choice_kind {
        0 => return write_sources(output, result),
        1 => {}
        _ => return Err(KernelError::InvalidInput),
    }

    let blocks = input.blocks.unwrap_or_default();
    let before = raw::items(blocks).ok_or(KernelError::InvalidInput)?;
    let Some(id) = raw::field(result, r#""tool_use_id""#).filter(|id| raw::is_string(id)) else {
        return output.append(blocks.as_bytes());
    };
    let mut target = None;
    for (index, item) in before.enumerate() {
        let Ok(item) = item else {
            return output.append(blocks.as_bytes());
        };
        if raw::field(item, r#""type""#) == Some(r#""web_search_call""#)
            && raw::field(item, r#""id""#) == Some(id)
        {
            target = Some(index);
        }
    }
    let Some(target) = target else {
        return output.append(blocks.as_bytes());
    };
    output.append(b"[")?;
    let start = output.position();
    let items = raw::items(blocks).ok_or(KernelError::InvalidInput)?;
    for (index, item) in items.enumerate() {
        let item = item?;
        output.separator(start)?;
        if index == target {
            write_with_sources(output, item, result)?;
        } else {
            output.append(item.as_bytes())?;
        }
    }
    output.append(b"]")
}
