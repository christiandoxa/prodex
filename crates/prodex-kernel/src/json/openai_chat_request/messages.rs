use std::fmt::{self, Write};

use super::{JsonKind, JsonOutput, JsonTree};

pub(super) fn read<'a, 'tree>(
    tree: &'tree JsonTree<'a>,
    request: usize,
) -> impl Iterator<Item = Message<'a>> + 'tree {
    let instructions = TextContent::read(tree, tree.field(request, &["instructions"]))
        .filter(|content| content.emits())
        .map(|content| Message::Text {
            role: "system",
            content,
        });

    let input = tree.field(request, &["input"]);
    let text_input = TextContent::read(tree, input)
        .filter(|content| content.emits())
        .map(|content| Message::Text {
            role: "user",
            content,
        });
    let items = input.filter(|_| text_input.is_none());
    let single = items.filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Object));
    let array = items.filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Array));
    let items = single
        .into_iter()
        .chain(
            array
                .into_iter()
                .flat_map(move |index| tree.children(index)),
        )
        .filter_map(move |index| Message::from_item(tree, index));

    instructions.into_iter().chain(text_input).chain(items)
}

pub(super) enum Message<'a> {
    Text {
        role: &'a str,
        content: TextContent<'a>,
    },
    Call {
        id: &'a str,
        namespace: Option<&'a str>,
        name: &'a str,
        arguments: &'a str,
    },
    Output {
        id: &'a str,
        content: &'a str,
    },
}

impl<'a> Message<'a> {
    fn from_item(tree: &JsonTree<'a>, item: usize) -> Option<Self> {
        let node = &tree.nodes[item];
        match node.kind {
            JsonKind::String => {
                return Self::nonempty_text("user", TextContent::Literal(node.text));
            }
            JsonKind::Object => {}
            _ => return None,
        }

        let kind = tree.field(item, &["type"]);
        match tree.string_at(kind) {
            Some("function_call") => {
                let function = tree.field(item, &["function"]);
                let name = tree
                    .field(item, &["name", "tool_name"])
                    .or_else(|| tree.field(function?, &["name"]));
                let name = tree
                    .string_at(name)
                    .filter(|name| !name.trim().is_empty())?;
                let arguments = tree
                    .field(item, &["arguments", "input"])
                    .or_else(|| tree.field(function?, &["arguments"]))
                    .map_or("{}", |index| stringified(tree, index));
                let namespace = tree
                    .string_field(item, &["namespace"])
                    .filter(|name| !name.trim().is_empty());
                Some(Self::Call {
                    id: call_id(tree, item).unwrap_or("call_1"),
                    namespace,
                    name,
                    arguments,
                })
            }
            Some("function_call_output") => {
                let id = call_id(tree, item).filter(|id| !id.trim().is_empty())?;
                let content = tree
                    .field(item, &["output", "content", "result", "error"])
                    .map_or("", |index| stringified(tree, index));
                Some(Self::Output { id, content })
            }
            Some("input_text") => {
                let text = tree.string_field(item, &["text"])?;
                Self::nonempty_text("user", TextContent::Literal(text))
            }
            Some("output_text") => {
                let text = tree.string_field(item, &["text"])?;
                Self::nonempty_text("assistant", TextContent::Literal(text))
            }
            content if kind.is_none() || content == Some("message") => {
                let content = TextContent::read(tree, tree.field(item, &["content"]))
                    .or_else(|| tree.string_field(item, &["text"]).map(TextContent::Literal))?;
                let role = tree.string_field(item, &["role"]).unwrap_or("user");
                Self::nonempty_text(role, content)
            }
            _ => None,
        }
    }

    fn nonempty_text(role: &'a str, content: TextContent<'a>) -> Option<Self> {
        content.emits().then_some(Self::Text { role, content })
    }

    pub(super) fn write(self, output: &mut JsonOutput, tree: &JsonTree<'_>) -> fmt::Result {
        match self {
            Self::Text { role, content } => {
                output.write_str(r#"{"content":""#)?;
                content.write_escaped(output, tree)?;
                output.write_str(r#"","role":"#)?;
                output.quoted(role)?;
                output.write_char('}')
            }
            Self::Call {
                id,
                namespace,
                name,
                arguments,
            } => {
                output.write_str(
                    r#"{"content":"","role":"assistant","tool_calls":[{"function":{"arguments":"#,
                )?;
                output.quoted(arguments)?;
                output.write_str(r#","name":""#)?;
                if let Some(namespace) = namespace {
                    output.escaped(namespace)?;
                    output.write_char('.')?;
                }
                output.escaped(name)?;
                output.write_str(r#""},"id":"#)?;
                output.quoted(id)?;
                output.write_str(r#","type":"function"}]}"#)
            }
            Self::Output { id, content } => {
                output.write_str(r#"{"content":"#)?;
                output.quoted(content)?;
                output.write_str(r#","role":"tool","tool_call_id":"#)?;
                output.quoted(id)?;
                output.write_char('}')
            }
        }
    }
}

fn call_id<'a>(tree: &JsonTree<'a>, item: usize) -> Option<&'a str> {
    tree.string_field(item, &["call_id", "tool_call_id", "id"])
}

fn stringified<'a>(tree: &JsonTree<'a>, index: usize) -> &'a str {
    tree.string_at(Some(index))
        .unwrap_or_else(|| tree.raw_value(index))
}

pub(super) enum TextContent<'a> {
    Literal(&'a str),
    Parts(usize),
}

impl<'a> TextContent<'a> {
    fn read(tree: &JsonTree<'a>, index: Option<usize>) -> Option<Self> {
        let mut cursor = index;
        let mut fallback = None;
        while let Some(index) = cursor {
            let node = &tree.nodes[index];
            match node.kind {
                JsonKind::String => return Some(Self::Literal(node.text)),
                JsonKind::Array => {
                    // Either field can make an array present. Rendering gives text precedence.
                    if tree.children(index).any(|part| {
                        ["text", "content"].into_iter().any(|key| {
                            tree.string_field(part, &[key])
                                .is_some_and(|text| !text.is_empty())
                        })
                    }) {
                        return Some(Self::Parts(index));
                    }
                    break;
                }
                JsonKind::Object => {
                    if let Some(text) = tree.string_field(index, &["text"]) {
                        return Some(Self::Literal(text));
                    }
                    fallback = tree.string_field(index, &["output_text"]).or(fallback);
                    cursor = tree.field(index, &["content"]);
                }
                _ => break,
            }
        }
        fallback.map(Self::Literal)
    }

    fn emits(&self) -> bool {
        match self {
            Self::Literal(text) => !text.is_empty(),
            Self::Parts(_) => true,
        }
    }

    fn write_escaped(self, output: &mut JsonOutput, tree: &JsonTree<'_>) -> fmt::Result {
        match self {
            Self::Literal(text) => output.escaped(text),
            Self::Parts(parts) => {
                let text = tree
                    .children(parts)
                    .filter_map(|part| {
                        tree.string_field(part, &["text"])
                            .or_else(|| tree.string_field(part, &["content"]))
                    })
                    .filter(|text| !text.is_empty());
                for (index, text) in text.enumerate() {
                    if index != 0 {
                        output.write_str(r"\n")?;
                    }
                    output.escaped(text)?;
                }
                Ok(())
            }
        }
    }
}
