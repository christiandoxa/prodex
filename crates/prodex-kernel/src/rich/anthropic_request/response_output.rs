use std::collections::HashMap;

use crate::KernelError;
use crate::json_scan::output::JsonOutput;
use crate::rich::{AnthropicResponsePlanItem, AnthropicResponsePlanKind};

use super::{AnthropicRequestKernelInput, raw, web_search};

const MAX_ITEMS: usize = 65_536;

enum Output<'a> {
    Message {
        start: usize,
        count: usize,
    },
    Materialized(&'a str),
    WebSearch {
        block: &'a str,
        id: &'a str,
        materialized: &'a str,
        result: Option<&'a str>,
    },
    Reasoning(&'a str),
}

pub(super) fn write(
    output: &mut JsonOutput,
    input: AnthropicRequestKernelInput<'_>,
) -> Result<(), KernelError> {
    let blocks = read_array(input.blocks)?;
    let materialized = read_array(input.content)?;
    if blocks.len() != materialized.len() {
        return Err(KernelError::InvalidInput);
    }
    let plan = read_plan(input.arguments.unwrap_or_default(), &blocks, &materialized)?;

    output.append(b"[")?;
    let start = output.position();
    for item in plan {
        output.separator(start)?;
        match item {
            Output::Message { start, count } => write_message(output, &blocks, start, count)?,
            Output::Materialized(value)
            | Output::WebSearch {
                materialized: value,
                result: None,
                ..
            } => {
                if value.starts_with('n') {
                    return Err(KernelError::InvalidInput);
                }
                output.append(value.as_bytes())?;
            }
            Output::WebSearch {
                block,
                id,
                result: Some(result),
                ..
            } => {
                web_search::write_item_start(output, id, r#""completed""#)?;
                web_search::write_block_queries(output, block)?;
                output.append(br#","sources":"#)?;
                web_search::write_sources(output, result)?;
                output.append(b"}}")?;
            }
            Output::Reasoning(block) => {
                let thinking = block_text(block, r#""thinking""#, r#""thinking""#)?;
                output
                    .append(br#"{"type":"reasoning","summary":[{"type":"summary_text","text":"#)?;
                output.append(thinking.as_bytes())?;
                output.append(b"}]}")?;
            }
        }
    }
    output.append(b"]")
}

fn read_array(raw: Option<&str>) -> Result<Vec<&str>, KernelError> {
    let items = raw::items(raw.unwrap_or_default()).ok_or(KernelError::InvalidInput)?;
    let mut array = Vec::new();
    for item in items {
        if array.len() == MAX_ITEMS {
            return Err(KernelError::InvalidInput);
        }
        array.push(item?);
    }
    Ok(array)
}

fn read_plan<'a>(
    raw_plan: &str,
    blocks: &[&'a str],
    materialized: &[&'a str],
) -> Result<Vec<Output<'a>>, KernelError> {
    use AnthropicResponsePlanKind as Kind;

    let items = raw::items(raw_plan).ok_or(KernelError::InvalidInput)?;
    let mut outputs = Vec::new();
    let mut latest_calls = HashMap::new();
    for (index, raw_item) in items.enumerate() {
        if index == MAX_ITEMS {
            return Err(KernelError::InvalidInput);
        }
        let item = plan_item(raw_item?)?;
        let block = *blocks
            .get(item.input_index)
            .ok_or(KernelError::InvalidInput)?;
        match item.kind {
            Kind::Message => outputs.push(Output::Message {
                start: item.start,
                count: item.count,
            }),
            Kind::ToolUse => outputs.push(Output::Materialized(materialized[item.input_index])),
            Kind::WebSearchCall => {
                let id = raw::field(block, r#""id""#)
                    .filter(|id| raw::is_string(id))
                    .ok_or(KernelError::InvalidInput)?;
                latest_calls.insert(id, outputs.len());
                outputs.push(Output::WebSearch {
                    block,
                    id,
                    materialized: materialized[item.input_index],
                    result: None,
                });
            }
            Kind::WebSearchResult => {
                // Association uses the most recent preceding call with the
                // same raw ID spelling. Each result replaces its prior sources.
                if let Some(id) = raw::field(block, r#""tool_use_id""#)
                    && let Some(&position) = latest_calls.get(id)
                    && let Some(Output::WebSearch { result, .. }) = outputs.get_mut(position)
                {
                    *result = Some(block);
                }
            }
            Kind::Reasoning => outputs.push(Output::Reasoning(block)),
        }
    }
    Ok(outputs)
}

fn plan_item(raw_item: &str) -> Result<AnthropicResponsePlanItem, KernelError> {
    let number = |key| {
        raw::field(raw_item, key)
            .and_then(raw::unsigned)
            .and_then(|number| i64::try_from(number).ok())
            .ok_or(KernelError::InvalidInput)
    };
    let index = |key| usize::try_from(number(key)?).map_err(|_| KernelError::InvalidInput);
    Ok(AnthropicResponsePlanItem {
        kind: AnthropicResponsePlanKind::try_from(number(r#""kind""#)?)
            .map_err(|_| KernelError::InvalidInput)?,
        start: index(r#""start""#)?,
        count: index(r#""count""#)?,
        input_index: index(r#""input_index""#)?,
    })
}

fn block_text<'a>(block: &'a str, kind: &str, field: &str) -> Result<&'a str, KernelError> {
    if raw::field(block, r#""type""#) != Some(kind) {
        return Err(KernelError::InvalidInput);
    }
    raw::field(block, field).ok_or(KernelError::InvalidInput)
}

fn write_message(
    output: &mut JsonOutput,
    blocks: &[&str],
    start: usize,
    count: usize,
) -> Result<(), KernelError> {
    let end = start.checked_add(count).ok_or(KernelError::InvalidInput)?;
    let range = blocks
        .get(start..end)
        .filter(|range| !range.is_empty())
        .ok_or(KernelError::InvalidInput)?;
    output.append(br#"{"type":"message","role":"assistant","content":["#)?;
    let start = output.position();
    for block in range {
        let text = block_text(block, r#""text""#, r#""text""#)?;
        output.separator(start)?;
        output.append(br#"{"type":"output_text","text":"#)?;
        output.append(text.as_bytes())?;
        output.append(b"}")?;
    }
    output.append(b"]}")
}
