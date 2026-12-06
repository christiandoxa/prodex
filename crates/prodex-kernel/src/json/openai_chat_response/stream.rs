use std::fmt::{self, Write};

use super::{JsonKind, JsonOutput, JsonTree, array_children, field, first_choice};
use crate::json::openai_compat_rtk::write_arguments;

pub(super) enum Event<'a> {
    Arguments {
        call_id: Option<&'a str>,
        arguments: &'a str,
        rtk_name: Option<&'a str>,
    },
    Text(&'a str),
    Completed,
}

impl<'a> Event<'a> {
    pub(super) fn openai(tree: &JsonTree<'a>, response: usize) -> Option<Self> {
        let choice = first_choice(tree, Some(response))?;
        let delta = tree.field(choice, &["delta"]);
        let tool = array_children(tree, field(tree, delta, &["tool_calls"])).next();
        let function = field(tree, tool, &["function"]);
        if let Some(arguments) = tree.string_at(field(tree, function, &["arguments"])) {
            return Some(Self::Arguments {
                call_id: tree.string_at(field(tree, tool, &["id"])),
                arguments,
                rtk_name: tree.string_at(field(tree, function, &["name"])),
            });
        }
        if let Some(text) = tree.string_at(field(tree, delta, &["content"])) {
            return Some(Self::Text(text));
        }
        tree.field(choice, &["finish_reason"])
            .filter(|&index| !matches!(tree.nodes[index].kind, JsonKind::Null))
            .map(|_| Self::Completed)
    }

    pub(super) fn deepseek(tree: &JsonTree<'a>, response: usize) -> Option<Self> {
        let choice = first_choice(tree, Some(response))?;
        let delta = tree.field(choice, &["delta"])?;
        if let Some(tool) = array_children(tree, tree.field(delta, &["tool_calls"])).next() {
            let function = tree.field(tool, &["function"]);
            return Some(Self::Arguments {
                call_id: tree.string_at(field(tree, Some(tool), &["id"])),
                arguments: tree.string_at(field(tree, function, &["arguments"]))?,
                rtk_name: None,
            });
        }
        Some(Self::Text(
            tree.string_at(field(tree, Some(delta), &["content"]))
                .unwrap_or_default(),
        ))
    }

    pub(super) fn write(self, output: &mut JsonOutput) -> fmt::Result {
        match self {
            Self::Arguments {
                call_id,
                arguments,
                rtk_name,
            } => {
                output.write_str("event: response.function_call_arguments.delta\ndata: {")?;
                if let Some(call_id) = call_id {
                    output.write_str(r#""call_id":"#)?;
                    output.quoted(call_id)?;
                    output.write_char(',')?;
                }
                output.write_str(r#""delta":"#)?;
                if let Some(name) = rtk_name {
                    write_arguments(output, name, arguments)?;
                } else {
                    output.quoted(arguments)?;
                }
                output.write_str(",\"type\":\"response.function_call_arguments.delta\"}\n\n")
            }
            Self::Text(delta) => {
                output.write_str("event: response.output_text.delta\ndata: {\"delta\":")?;
                output.quoted(delta)?;
                output.write_str(",\"type\":\"response.output_text.delta\"}\n\n")
            }
            Self::Completed => output.write_str("event: response.completed\ndata: {}\n\n"),
        }
    }
}
