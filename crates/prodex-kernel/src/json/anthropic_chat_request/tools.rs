use std::fmt::{self, Write};

use super::{
    JsonKind, JsonOutput, JsonTree, Rejection, comma_if_needed, write_optional_field,
    write_tool_name,
};

pub(super) fn validate(tree: &JsonTree<'_>, tools: Option<usize>) -> Result<(), Rejection> {
    let Some(tools) = tools else {
        return Ok(());
    };
    if !matches!(tree.nodes[tools].kind, JsonKind::Array) {
        return Err("Responses `tools` must be an array".into());
    }
    for tool in tree.children(tools) {
        if !matches!(tree.nodes[tool].kind, JsonKind::Object) {
            return Err("Responses function tool must be an object".into());
        }
        if tree
            .string_field(tool_function(tree, tool), &["name"])
            .is_none()
        {
            return Err("Responses function tool must contain name".into());
        }
    }
    Ok(())
}

fn tool_function(tree: &JsonTree<'_>, tool: usize) -> usize {
    tree.field(tool, &["function"])
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Object))
        .unwrap_or(tool)
}

pub(super) fn write_tools(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    tools: Option<usize>,
    web_search: Option<WebSearch>,
) -> fmt::Result {
    let mut tools = tools
        .into_iter()
        .flat_map(|index| tree.children(index))
        .peekable();
    if tools.peek().is_none() && web_search.is_none() {
        return Ok(());
    }
    output.write_str(",\"tools\":[")?;
    let mut wrote = false;
    for tool in tools {
        comma_if_needed(output, &mut wrote)?;
        write_tool(output, tree, tool)?;
    }
    if let Some(web_search) = web_search {
        comma_if_needed(output, &mut wrote)?;
        web_search.write(output, tree)?;
    }
    output.write_char(']')
}

fn write_tool(output: &mut JsonOutput, tree: &JsonTree<'_>, tool: usize) -> fmt::Result {
    let function = tool_function(tree, tool);
    let name = tree.string_field(function, &["name"]).ok_or(fmt::Error)?;
    let namespace = tree
        .string_field(function, &["namespace"])
        .unwrap_or_default();
    let parameters = tree
        .field(function, &["parameters"])
        .map(|index| tree.raw_value(index))
        .unwrap_or(r#"{"properties":{},"type":"object"}"#);
    output.write_char('{')?;
    if let Some(description) = tree.field(function, &["description"]) {
        write!(output, "\"description\":{},", tree.raw_value(description))?;
    }
    write!(output, "\"input_schema\":{parameters},\"name\":")?;
    write_tool_name(output, namespace, name)?;
    output.write_char('}')
}

#[derive(Clone, Copy)]
pub(super) struct WebSearch {
    allowed_domains: Option<usize>,
    blocked_domains: Option<usize>,
    user_location: Option<usize>,
    max_uses: Option<usize>,
    pub(super) context_size: Option<&'static str>,
}

impl WebSearch {
    pub(super) fn read(
        tree: &JsonTree<'_>,
        options: Option<usize>,
    ) -> Result<Option<Self>, Rejection> {
        let Some(options) = options else {
            return Ok(None);
        };
        if !matches!(tree.nodes[options].kind, JsonKind::Object) {
            return Err("web_search_options must be an object".into());
        }
        for index in tree.children(options) {
            let key = tree.nodes[index].key;
            if !matches!(
                key,
                "search_context_size"
                    | "allowed_domains"
                    | "blocked_domains"
                    | "user_location"
                    | "max_uses"
            ) {
                return Err(format!(
                    "Anthropic Messages does not translate web_search_options field `{key}`"
                )
                .into());
            }
        }

        let field = |key| tree.field(options, &[key]);
        let allowed_domains = field("allowed_domains");
        let blocked_domains = field("blocked_domains");
        if allowed_domains.is_some() && blocked_domains.is_some() {
            return Err(
                "Anthropic web search cannot combine allowed_domains and blocked_domains".into(),
            );
        }
        for (key, domains) in [
            ("allowed_domains", allowed_domains),
            ("blocked_domains", blocked_domains),
        ] {
            let Some(index) = domains else {
                continue;
            };
            if !matches!(tree.nodes[index].kind, JsonKind::Array) {
                return Err(format!("Anthropic web search {key} must be an array").into());
            }
            if tree
                .children(index)
                .any(|domain| tree.string_at(Some(domain)).is_none_or(str::is_empty))
            {
                return Err(format!(
                    "Anthropic web search {key} entries must be non-empty strings"
                )
                .into());
            }
        }
        let max_uses = field("max_uses");
        if max_uses.is_some_and(|index| {
            let raw = tree.raw_value(index);
            !matches!(tree.nodes[index].kind, JsonKind::Number)
                || !raw.bytes().all(|byte| byte.is_ascii_digit())
                || !raw.parse::<u64>().is_ok_and(|count| count > 0)
        }) {
            return Err("Anthropic web search max_uses must be a positive integer".into());
        }
        let user_location = field("user_location");
        if user_location.is_some_and(|index| !matches!(tree.nodes[index].kind, JsonKind::Object)) {
            return Err("Anthropic web search user_location must be an object".into());
        }
        let context_size = match field("search_context_size") {
            None => None,
            Some(index) => Some(match tree.string_at(Some(index)) {
                Some("low") => "low",
                Some("medium") => "medium",
                Some("high") => "high",
                _ => {
                    return Err(
                        "Anthropic web search search_context_size must be low, medium, or high"
                            .into(),
                    );
                }
            }),
        };

        Ok(Some(Self {
            allowed_domains,
            blocked_domains,
            user_location,
            max_uses,
            context_size,
        }))
    }

    fn write(&self, output: &mut JsonOutput, tree: &JsonTree<'_>) -> fmt::Result {
        output.write_str(r#"{"name":"web_search","type":"web_search_20250305""#)?;
        for (key, index) in [
            ("allowed_domains", self.allowed_domains),
            ("blocked_domains", self.blocked_domains),
            ("user_location", self.user_location),
            ("max_uses", self.max_uses),
        ] {
            write_optional_field(output, tree, key, index)?;
        }
        output.write_char('}')
    }
}

pub(super) enum ToolChoice<'a> {
    Unspecified,
    Disabled,
    Auto,
    Required,
    Named { namespace: &'a str, name: &'a str },
}

impl<'a> ToolChoice<'a> {
    pub(super) fn read(tree: &JsonTree<'a>, index: Option<usize>) -> Result<Self, Rejection> {
        let Some(index) = index else {
            return Ok(Self::Unspecified);
        };
        if let Some(value) = tree.string_at(Some(index)) {
            return match value {
                "auto" => Ok(Self::Auto),
                "required" => Ok(Self::Required),
                "none" => Ok(Self::Disabled),
                _ => Err(format!("unsupported Responses tool_choice `{value}`").into()),
            };
        }
        if tree.string_field(index, &["type"]) != Some("function") {
            return Err("unsupported Responses tool_choice shape".into());
        }
        let name = tree.field(index, &["name"]).or_else(|| {
            let function = tree.field(index, &["function"])?;
            tree.field(function, &["name"])
        });
        let name = tree
            .string_at(name)
            .ok_or("function tool_choice must contain name")?;
        let namespace = tree.string_field(index, &["namespace"]).unwrap_or_default();
        Ok(Self::Named { namespace, name })
    }

    pub(super) fn write(&self, output: &mut JsonOutput) -> fmt::Result {
        match self {
            Self::Unspecified | Self::Disabled => Ok(()),
            Self::Auto => output.write_str(r#","tool_choice":{"type":"auto"}"#),
            Self::Required => output.write_str(r#","tool_choice":{"type":"any"}"#),
            Self::Named { namespace, name } => {
                output.write_str(r#","tool_choice":{"name":"#)?;
                write_tool_name(output, namespace, name)?;
                output.write_str(r#","type":"tool"}"#)
            }
        }
    }
}
