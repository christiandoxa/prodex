use std::fmt::{self, Write};

use crate::KernelError;
use crate::json::tree::{JsonOutput, JsonTree};
use crate::json::{JsonKind, JsonNode};

/// Ordered operations for complete Gemini chat-assistant message assembly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum GeminiChatAssistantResponseOperation {
    BlockedToolCallPlan = 0,
    Assemble = 1,
}

/// Maximum serialized input accepted by the complete chat-assistant transform.
pub const GEMINI_CHAT_ASSISTANT_MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;

/// Plans ordered external blocked-tool callbacks or assembles their results.
pub fn gemini_chat_assistant_response_kernel(
    nodes: &[JsonNode<'_>],
    raw: &str,
    operation: GeminiChatAssistantResponseOperation,
) -> Result<Option<Vec<u8>>, KernelError> {
    if raw.is_empty()
        || raw.len() > GEMINI_CHAT_ASSISTANT_MAX_INPUT_BYTES
        || nodes.len() > GEMINI_CHAT_ASSISTANT_MAX_INPUT_BYTES
    {
        return Err(KernelError::InvalidInput);
    }
    let tree = JsonTree::new(nodes, raw)?;
    if !matches!(tree.nodes[0].kind, JsonKind::Array) {
        return Err(KernelError::InvalidInput);
    }
    let mut entries = tree.children(0);
    let mut output = JsonOutput::default();
    match operation {
        GeminiChatAssistantResponseOperation::BlockedToolCallPlan => {
            let response = entries.next().ok_or(KernelError::InvalidInput)?;
            if entries.next().is_some() {
                return Err(KernelError::InvalidInput);
            }
            write_callback_plan(&mut output, &tree, response).map_err(|_| KernelError::Capacity)?;
        }
        GeminiChatAssistantResponseOperation::Assemble => {
            let [
                Some(response),
                Some(data),
                Some(blocked),
                Some(wrapped),
                Some(metadata),
                Some(request_id),
            ] = std::array::from_fn(|_| entries.next())
            else {
                return Err(KernelError::InvalidInput);
            };
            if entries.next().is_some() {
                return Err(KernelError::InvalidInput);
            }
            let Some(parts) = parts(&tree, response) else {
                return Ok(None);
            };
            let request_id = text(&tree, Some(request_id)).ok_or(KernelError::InvalidInput)?;
            let assembly = Assembly::read(
                &tree,
                parts,
                PreparedParts {
                    data,
                    blocked,
                    wrapped,
                },
            )?;
            if !assembly
                .write(&mut output, &tree, metadata, request_id)
                .map_err(|_| KernelError::Capacity)?
            {
                return Ok(None);
            }
        }
    }
    Ok(Some(output.into_bytes()))
}

pub(crate) fn first_candidate(tree: &JsonTree<'_>, response: usize) -> Option<usize> {
    let candidates = tree.field(response, &["candidates"])?;
    if !matches!(tree.nodes[candidates].kind, JsonKind::Array) {
        return None;
    }
    tree.nodes[candidates].first_child
}

pub(crate) fn parts(tree: &JsonTree<'_>, response: usize) -> Option<usize> {
    let candidate = first_candidate(tree, response)?;
    let content = tree.field(candidate, &["content"])?;
    tree.field(content, &["parts"])
        .filter(|&parts| matches!(tree.nodes[parts].kind, JsonKind::Array))
}

fn text<'a>(tree: &JsonTree<'a>, index: Option<usize>) -> Option<&'a str> {
    let node = &tree.nodes[index?];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn field_text<'a>(tree: &JsonTree<'a>, parent: usize, key: &str) -> Option<&'a str> {
    text(tree, tree.field(parent, &[key]))
}

fn is_thought(tree: &JsonTree<'_>, part: usize) -> bool {
    tree.field(part, &["thought"])
        .is_some_and(|index| matches!(tree.nodes[index].kind, JsonKind::True))
}

fn write_callback_plan(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    response: usize,
) -> fmt::Result {
    let calls = parts(tree, response)
        .into_iter()
        .flat_map(|parts| tree.children(parts))
        .filter_map(|part| tree.field(part, &["functionCall"]));
    output.write_char('[')?;
    for (index, call) in calls.enumerate() {
        if index != 0 {
            output.write_char(',')?;
        }
        let name = field_text(tree, call, "name").unwrap_or("tool_call");
        let arguments = tree
            .field(call, &["args"])
            .map_or("{}", |index| tree.raw_value(index));
        output.write_str(r#"{"name":"#)?;
        output.quoted(name)?;
        write!(output, ",\"args\":{arguments}}}")?;
    }
    output.write_char(']')
}

struct PreparedParts {
    data: usize,
    blocked: usize,
    wrapped: usize,
}

struct Assembly<'a> {
    parts: Vec<Part<'a>>,
    native_parts: Vec<usize>,
    suppress_visible: bool,
}

struct Part<'a> {
    index: usize,
    thought: bool,
    reasoning: Option<&'a str>,
    visible: Option<&'a str>,
    special: Option<&'a str>,
    media: Option<usize>,
    call: Option<Call<'a>>,
}

#[derive(Clone, Copy)]
enum Call<'a> {
    Blocked(&'a str),
    Allowed { index: usize, arguments: &'a str },
}

impl<'a> Call<'a> {
    fn blocked_text(self) -> Option<&'a str> {
        match self {
            Self::Blocked(text) => Some(text),
            Self::Allowed { .. } => None,
        }
    }
}

impl<'a> Assembly<'a> {
    fn read(
        tree: &JsonTree<'a>,
        parts: usize,
        prepared: PreparedParts,
    ) -> Result<Self, KernelError> {
        if [prepared.data, prepared.blocked, prepared.wrapped]
            .into_iter()
            .any(|index| !matches!(tree.nodes[index].kind, JsonKind::Array))
        {
            return Err(KernelError::InvalidInput);
        }
        let mut assembly = Self {
            parts: Vec::new(),
            native_parts: Vec::new(),
            suppress_visible: false,
        };
        let mut all_data = tree.children(prepared.data);
        let mut blocked = tree.children(prepared.blocked);
        let mut wrapped = tree.children(prepared.wrapped);
        for index in tree.children(parts) {
            let data = all_data.next().ok_or(KernelError::InvalidInput)?;
            let visible = nullable_text(tree, data, "visible")?;
            let special = nullable_text(tree, data, "special")?;
            let media = tree
                .field(data, &["media"])
                .ok_or(KernelError::InvalidInput)?;
            let media = match tree.nodes[media].kind {
                JsonKind::Null => None,
                JsonKind::Object => Some(media),
                _ => return Err(KernelError::InvalidInput),
            };
            let call = if let Some(call) = tree.field(index, &["functionCall"]) {
                let blocked = blocked.next().ok_or(KernelError::InvalidInput)?;
                let arguments = text(tree, wrapped.next()).ok_or(KernelError::InvalidInput)?;
                assembly.suppress_visible = true;
                Some(match tree.nodes[blocked].kind {
                    JsonKind::String => Call::Blocked(tree.nodes[blocked].text),
                    JsonKind::Null => Call::Allowed {
                        index: call,
                        arguments,
                    },
                    _ => return Err(KernelError::InvalidInput),
                })
            } else {
                None
            };
            let thought = is_thought(tree, index);
            let reasoning = thought.then(|| field_text(tree, index, "text")).flatten();
            assembly
                .parts
                .try_reserve(1)
                .map_err(|_| KernelError::Capacity)?;
            assembly.parts.push(Part {
                index,
                thought,
                reasoning,
                visible,
                special,
                media,
                call,
            });

            // Media always keeps its source part. Video-only parts retain the first raw match.
            if media.is_some()
                || (tree.field(index, &["videoMetadata"]).is_some()
                    && !assembly
                        .native_parts
                        .iter()
                        .any(|&prior| tree.raw_value(prior) == tree.raw_value(index)))
            {
                assembly
                    .native_parts
                    .try_reserve(1)
                    .map_err(|_| KernelError::Capacity)?;
                assembly.native_parts.push(index);
            }
        }
        if all_data.next().is_some() || blocked.next().is_some() || wrapped.next().is_some() {
            return Err(KernelError::InvalidInput);
        }
        Ok(assembly)
    }

    fn write(
        &self,
        output: &mut JsonOutput,
        tree: &JsonTree<'_>,
        metadata: usize,
        request_id: &str,
    ) -> Result<bool, fmt::Error> {
        let has_reasoning = self.parts.iter().any(|part| nonempty(part.reasoning));
        let has_media = self.parts.iter().any(|part| part.media.is_some());
        let has_calls = self
            .parts
            .iter()
            .any(|part| matches!(part.call, Some(Call::Allowed { .. })));
        let has_content = self.parts.iter().any(|part| {
            (!self.suppress_visible && part.reasoning.is_none() && nonempty(part.visible))
                || nonempty(part.special)
                || nonempty(part.call.and_then(Call::blocked_text))
        });
        if !(has_content || has_reasoning || has_media || has_calls) {
            return Ok(false);
        }

        output.write_str(r#"{"role":"assistant","content":"#)?;
        if has_content {
            self.write_content(output)?;
        } else if has_calls {
            output.write_str(r#""""#)?;
        } else {
            output.write_str("null")?;
        }
        if has_reasoning {
            output.write_str(r#","reasoning_content":""#)?;
            for reasoning in self.parts.iter().filter_map(|part| part.reasoning) {
                output.escaped(reasoning)?;
            }
            output.write_char('"')?;
        }
        if has_media {
            output.write_str(r#","gemini_media_content":"#)?;
            write_raw_array(
                output,
                tree,
                self.parts.iter().filter_map(|part| part.media),
            )?;
        }
        if !self.native_parts.is_empty() {
            output.write_str(r#","gemini_native_parts":"#)?;
            write_raw_array(output, tree, self.native_parts.iter().copied())?;
        }
        if !matches!(tree.nodes[metadata].kind, JsonKind::Null) {
            write!(output, ",\"gemini_metadata\":{}", tree.raw_value(metadata))?;
        }
        if has_calls {
            self.write_calls(output, tree, request_id)?;
        }
        output.write_char('}')?;
        Ok(true)
    }

    fn write_content(&self, output: &mut JsonOutput) -> fmt::Result {
        output.write_char('"')?;
        let mut has_text = false;
        for part in &self.parts {
            if !part.thought
                && !self.suppress_visible
                && let Some(visible) = part.visible
            {
                output.escaped(visible)?;
                has_text |= !visible.is_empty();
            }
            for text in [part.special, part.call.and_then(Call::blocked_text)]
                .into_iter()
                .flatten()
            {
                if has_text {
                    output.write_str(r"\n")?;
                }
                output.escaped(text)?;
                has_text |= !text.is_empty();
            }
        }
        output.write_char('"')
    }

    fn write_calls(
        &self,
        output: &mut JsonOutput,
        tree: &JsonTree<'_>,
        request_id: &str,
    ) -> fmt::Result {
        output.write_str(r#","tool_calls":["#)?;
        let mut wrote = false;
        for (part_index, part) in self.parts.iter().enumerate() {
            let Some(Call::Allowed { index, arguments }) = part.call else {
                continue;
            };
            if wrote {
                output.write_char(',')?;
            }
            output.write_str(r#"{"id":"#)?;
            if let Some(id) = field_text(tree, index, "id").filter(|id| !id.trim().is_empty()) {
                output.quoted(id)?;
            } else {
                // The host supplies the request ID as decimal text.
                write!(output, "\"call_gemini_{request_id}_{part_index}\"")?;
            }
            output.write_str(r#","type":"function","function":{"name":"#)?;
            output.quoted(field_text(tree, index, "name").unwrap_or("tool_call"))?;
            output.write_str(r#","arguments":"#)?;
            output.quoted(arguments)?;
            output.write_char('}')?;
            let signature = field_text(tree, part.index, "thoughtSignature")
                .or_else(|| field_text(tree, index, "thoughtSignature"));
            if let Some(signature) = signature {
                output.write_str(r#","gemini_thought_signature":"#)?;
                output.quoted(signature)?;
            }
            output.write_char('}')?;
            wrote = true;
        }
        output.write_char(']')
    }
}

fn nullable_text<'a>(
    tree: &JsonTree<'a>,
    parent: usize,
    key: &str,
) -> Result<Option<&'a str>, KernelError> {
    let index = tree
        .field(parent, &[key])
        .ok_or(KernelError::InvalidInput)?;
    match tree.nodes[index].kind {
        JsonKind::Null => Ok(None),
        JsonKind::String => Ok(Some(tree.nodes[index].text)),
        _ => Err(KernelError::InvalidInput),
    }
}

fn nonempty(text: Option<&str>) -> bool {
    text.is_some_and(|text| !text.is_empty())
}

fn write_raw_array(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    values: impl Iterator<Item = usize>,
) -> fmt::Result {
    output.write_char('[')?;
    for (index, value) in values.enumerate() {
        if index != 0 {
            output.write_char(',')?;
        }
        output.write_str(tree.raw_value(value))?;
    }
    output.write_char(']')
}
