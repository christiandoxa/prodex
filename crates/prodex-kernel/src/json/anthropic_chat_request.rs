use std::borrow::Cow;
use std::fmt::{self, Write};

use super::tree::{JsonOutput, JsonTree};
use super::{JsonKind, JsonNode};
use crate::KernelError;

mod messages;
mod tools;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnthropicChatRequestTransform {
    Body(Vec<u8>),
    Degraded {
        body: Vec<u8>,
        context_size: &'static str,
    },
    Rejected(String),
}

type Rejection = Cow<'static, str>;

pub fn transform_anthropic_chat_request(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<AnthropicChatRequestTransform, KernelError> {
    let tree = JsonTree::new(nodes, raw)?;
    let request = match Request::read(&tree) {
        Ok(request) => request,
        Err(reason) => return Ok(AnthropicChatRequestTransform::Rejected(reason.into_owned())),
    };
    let mut output = JsonOutput::default();
    request
        .write(&mut output, &tree)
        .map_err(|_| KernelError::Capacity)?;
    let body = output.into_bytes();
    let context_size = request.web_search.and_then(|search| search.context_size);
    if let Some(context_size) = context_size
        && !matches!(request.choice, tools::ToolChoice::Disabled)
    {
        return Ok(AnthropicChatRequestTransform::Degraded { body, context_size });
    }
    Ok(AnthropicChatRequestTransform::Body(body))
}

struct Request<'a> {
    messages: usize,
    stop: Option<usize>,
    tools: Option<usize>,
    web_search: Option<tools::WebSearch>,
    choice: tools::ToolChoice<'a>,
}

impl<'a> Request<'a> {
    fn read(tree: &JsonTree<'a>) -> Result<Self, Rejection> {
        if !matches!(tree.nodes[0].kind, JsonKind::Object) {
            return Err("translated request body must be a JSON object".into());
        }
        for field in tree.children(0) {
            let node = &tree.nodes[field];
            match node.key {
                "parallel_tool_calls" if !matches!(node.kind, JsonKind::True) => {
                    return Err("Anthropic Messages only accepts `parallel_tool_calls=true`".into());
                }
                "model"
                | "messages"
                | "max_tokens"
                | "stream"
                | "temperature"
                | "top_p"
                | "stop"
                | "tools"
                | "tool_choice"
                | "stream_options"
                | "web_search_options"
                | "parallel_tool_calls" => {}
                field => {
                    return Err(format!(
                        "Anthropic Messages does not translate chat field `{field}`"
                    )
                    .into());
                }
            }
        }

        let field = |key| tree.field(0, &[key]);
        let messages = messages::validate(tree, field("messages"))?;
        let stop = field("stop");
        if stop.is_some_and(|index| {
            !matches!(tree.nodes[index].kind, JsonKind::String | JsonKind::Array)
        }) {
            return Err("Responses `stop` must be a string or array".into());
        }
        let tools = field("tools");
        tools::validate(tree, tools)?;
        let web_search = tools::WebSearch::read(tree, field("web_search_options"))?;
        let choice = tools::ToolChoice::read(tree, field("tool_choice"))?;
        Ok(Self {
            messages,
            stop,
            tools,
            web_search,
            choice,
        })
    }

    fn write(&self, output: &mut JsonOutput, tree: &JsonTree<'_>) -> fmt::Result {
        let field = |key| tree.field(0, &[key]);
        let raw = |key| field(key).map(|index| tree.raw_value(index));
        write!(
            output,
            "{{\"max_tokens\":{},\"messages\":",
            raw("max_tokens").unwrap_or("4096")
        )?;
        messages::write_messages(output, tree, self.messages)?;
        write!(output, ",\"model\":{}", raw("model").unwrap_or(r#""auto""#))?;
        if let Some(stop) = self.stop {
            output.write_str(",\"stop_sequences\":")?;
            let value = tree.raw_value(stop);
            if matches!(tree.nodes[stop].kind, JsonKind::String) {
                write!(output, "[{value}]")?;
            } else {
                output.write_str(value)?;
            }
        }
        let stream =
            field("stream").is_some_and(|index| matches!(tree.nodes[index].kind, JsonKind::True));
        write!(output, ",\"stream\":{stream}")?;
        messages::write_system(output, tree, self.messages)?;
        write_optional_field(output, tree, "temperature", field("temperature"))?;
        if !matches!(self.choice, tools::ToolChoice::Disabled) {
            tools::write_tools(output, tree, self.tools, self.web_search)?;
        }
        self.choice.write(output)?;
        write_optional_field(output, tree, "top_p", field("top_p"))?;
        output.write_char('}')
    }
}

fn text<'a>(tree: &JsonTree<'a>, index: Option<usize>) -> Option<&'a str> {
    let node = &tree.nodes[index?];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn field_text<'a>(tree: &JsonTree<'a>, parent: usize, key: &str) -> Option<&'a str> {
    text(tree, tree.field(parent, &[key]))
}

fn write_tool_name(output: &mut JsonOutput, namespace: &str, name: &str) -> fmt::Result {
    let split = if namespace.is_empty() {
        name.rsplit_once('.')
            .filter(|(prefix, suffix)| !prefix.is_empty() && !suffix.is_empty())
    } else {
        Some((namespace, name))
    };
    if let Some((prefix, suffix)) = split {
        output.write_char('"')?;
        output.escaped(prefix)?;
        output.write_str("--")?;
        output.escaped(suffix)?;
        output.write_char('"')
    } else {
        output.quoted(name)
    }
}

fn write_optional_field(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    key: &str,
    index: Option<usize>,
) -> fmt::Result {
    if let Some(index) = index {
        write!(output, ",\"{key}\":{}", tree.raw_value(index))?;
    }
    Ok(())
}

fn comma_if_needed(output: &mut JsonOutput, written: &mut bool) -> fmt::Result {
    if *written {
        output.write_char(',')?;
    }
    *written = true;
    Ok(())
}
