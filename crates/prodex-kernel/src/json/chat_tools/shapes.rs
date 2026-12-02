use std::fmt::{self, Write};

use super::{
    FUNCTION_START, JsonKind, JsonOutput, JsonTree, NamespaceFormat, array_field, is_web_search,
    nonblank, text_at, text_field, write_qualified_name,
};

const PARAMETER_KEYS: [&str; 4] = [
    "parameters",
    "parametersJsonSchema",
    "input_schema",
    "schema",
];

const PATCH_GUIDANCE: &str = "Call this custom/freeform tool with the exact Codex apply_patch grammar in the `input` string field. The first line must be `*** Begin Patch`, the last line must be `*** End Patch`, and hunks must use `*** Add File:`, `*** Delete File:`, or `*** Update File:`. For `*** Add File: path`, every new file content line must start with `+`; for example `+hello`, and a blank content line is `+`. Do not pass unified diff headers such as `--- a/...` or `+++ b/...` as the top-level input.";
const CUSTOM_GUIDANCE: &str =
    "Call this custom/freeform tool with the exact raw tool input in the `input` string field.";

struct ToolList<'a> {
    output: &'a mut JsonOutput,
    emitted: bool,
}

impl ToolList<'_> {
    fn begin(&mut self) -> fmt::Result {
        if self.emitted {
            self.output.write_char(',')?;
        }
        self.emitted = true;
        self.output.write_str(FUNCTION_START)
    }

    fn function_fields(&mut self, tree: &JsonTree<'_>, index: usize) -> fmt::Result {
        description(self.output, tree, index)?;
        parameters(self.output, tree, index, &PARAMETER_KEYS)?;
        if let Some(strict) = tree
            .field(index, &["strict"])
            .filter(|&strict| matches!(tree.nodes[strict].kind, JsonKind::False | JsonKind::True))
        {
            write!(self.output, r#","strict":{}"#, tree.raw_value(strict))?;
        }
        self.output.write_str("}}")
    }

    fn custom(&mut self, tree: &JsonTree<'_>, index: usize, name: &str) -> fmt::Result {
        let patch = name == "apply_patch";
        let description = description_text(tree, index).unwrap_or("Freeform custom tool input.");
        self.begin()?;
        self.output.quoted(name)?;
        self.output.write_str(r#","description":""#)?;
        self.output.escaped(description)?;
        self.output.write_str(r"\n\n")?;
        self.output.escaped(if patch {
            PATCH_GUIDANCE
        } else {
            CUSTOM_GUIDANCE
        })?;
        if let Some(format) = tree.field(index, &["format"]) {
            self.output
                .write_str(r"\n\nOriginal custom tool format JSON: ")?;
            self.output.escaped(tree.raw_value(format))?;
        }
        self.output.write_str(
            r#"","parameters":{"type":"object","properties":{"input":{"type":"string","description":"#,
        )?;
        self.output.quoted(if patch {
            "Exact raw apply_patch input. For Add File, prefix every new file content line with '+'."
        } else {
            "Exact raw input for the custom/freeform tool."
        })?;
        self.output
            .write_str(r#"}},"required":["input"],"additionalProperties":false}}}"#)
    }

    fn function(&mut self, tree: &JsonTree<'_>, index: usize, kind: &str) -> fmt::Result {
        let name = text_field(tree, index, &["name"]);
        if kind == "custom"
            && let Some(name) = name.filter(nonblank)
        {
            return self.custom(tree, index, name);
        }
        let function = if kind == "function" {
            tree.field(index, &["function"])
                .filter(|&nested| matches!(tree.nodes[nested].kind, JsonKind::Object))
                .unwrap_or(index)
        } else {
            if !name.is_some_and(|name| kind.starts_with("mcp") || name.starts_with("mcp__"))
                || tree.field(index, &PARAMETER_KEYS).is_none()
            {
                return Ok(());
            }
            index
        };
        if let Some(name) = text_field(tree, function, &["name"]).filter(nonblank) {
            self.begin()?;
            self.output.quoted(name)?;
            self.function_fields(tree, function)?;
        }
        Ok(())
    }

    fn namespace(&mut self, tree: &JsonTree<'_>, index: usize) -> fmt::Result {
        let Some(namespace) = text_field(tree, index, &["name"]).filter(nonblank) else {
            return Ok(());
        };
        if let Some(children) = array_field(tree, index, "tools") {
            for tool in tree.children(children) {
                if text_field(tree, tool, &["type"]) == Some("function")
                    && let Some(name) = text_field(tree, tool, &["name"]).filter(nonblank)
                {
                    self.begin()?;
                    write_qualified_name(
                        self.output,
                        namespace,
                        name,
                        NamespaceFormat::AsProvided,
                    )?;
                    self.function_fields(tree, tool)?;
                }
            }
        }
        Ok(())
    }

    fn search(&mut self, tree: &JsonTree<'_>, index: usize) -> fmt::Result {
        self.begin()?;
        self.output.write_str(r#""tool_search""#)?;
        description(self.output, tree, index)?;
        parameters(self.output, tree, index, &["parameters"])?;
        self.output.write_str("}}")
    }

    fn mcp(&mut self, tree: &JsonTree<'_>, index: usize) -> fmt::Result {
        let Some(server) = text_field(
            tree,
            index,
            &["mcp_server_name", "server_label", "server_name", "name"],
        ) else {
            return Ok(());
        };
        let Some(server_segment) = segment(server) else {
            return Ok(());
        };
        let description = description_text(tree, index);
        for name in mcp_names(tree, index)? {
            let Some(name_segment) = segment(name) else {
                continue;
            };
            self.begin()?;
            self.output.write_char('"')?;
            if !name.trim().starts_with("mcp__") {
                self.output.write_str("mcp__")?;
                write_segment(self.output, server_segment)?;
                self.output.write_str("__")?;
            }
            write_segment(self.output, name_segment)?;
            self.output.write_str(r#"","description":"#)?;
            if let Some(description) = description {
                self.output.quoted(description)?;
            } else {
                self.output.write_str(r#""MCP tool "#)?;
                self.output.escaped(name)?;
                self.output.write_str(" from ")?;
                self.output.escaped(server)?;
                self.output.write_str(r#".""#)?;
            }
            self.output
                .write_str(r#","parameters":{"type":"object","additionalProperties":true}}}"#)?;
        }
        Ok(())
    }
}

fn description_text<'a>(tree: &JsonTree<'a>, index: usize) -> Option<&'a str> {
    text_field(tree, index, &["description"]).filter(nonblank)
}

fn description(output: &mut JsonOutput, tree: &JsonTree<'_>, index: usize) -> fmt::Result {
    if let Some(description) = description_text(tree, index) {
        output.write_str(r#","description":"#)?;
        output.quoted(description)?;
    }
    Ok(())
}

fn parameters(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    index: usize,
    keys: &[&str],
) -> fmt::Result {
    if let Some(parameters) = tree.field(index, keys) {
        write!(output, r#","parameters":{}"#, tree.raw_value(parameters))?;
    }
    Ok(())
}

fn segment(text: &str) -> Option<&str> {
    let start = text.find(|ch: char| ch.is_ascii_alphanumeric())?;
    let end = text.rfind(|ch: char| ch.is_ascii_alphanumeric())?;
    Some(&text[start..=end])
}

fn write_segment(output: &mut JsonOutput, segment: &str) -> fmt::Result {
    for ch in segment.chars() {
        output.write_char(if ch.is_ascii_alphanumeric() || ch == '_' {
            ch
        } else {
            '_'
        })?;
    }
    Ok(())
}

fn mcp_names<'a>(tree: &JsonTree<'a>, index: usize) -> Result<Vec<&'a str>, fmt::Error> {
    let allowed = array_field(tree, index, "allowed_tools")
        .into_iter()
        .flat_map(|array| tree.children(array))
        .filter_map(|name| text_at(tree, name).map(str::trim).filter(nonblank));
    let default_enabled = tree
        .field(index, &["default_config"])
        .and_then(|config| tree.field(config, &["enabled"]))
        .is_none_or(|enabled| !matches!(tree.nodes[enabled].kind, JsonKind::False));
    let configured = tree
        .field(index, &["configs"])
        .filter(|&configs| matches!(tree.nodes[configs].kind, JsonKind::Object))
        .into_iter()
        .flat_map(|configs| tree.children(configs))
        .filter_map(|config| {
            match tree
                .field(config, &["enabled"])
                .map(|field| tree.nodes[field].kind)
            {
                Some(JsonKind::False) => None,
                Some(JsonKind::True) => Some(tree.nodes[config].key),
                _ => default_enabled.then_some(tree.nodes[config].key),
            }
        });
    let mut names = Vec::new();
    for name in allowed.chain(configured) {
        names.try_reserve(1).map_err(|_| fmt::Error)?;
        names.push(name);
    }
    names.sort_unstable();
    names.dedup();
    Ok(names)
}

pub(super) fn tools(tree: &JsonTree<'_>, output: &mut JsonOutput) -> Result<bool, fmt::Error> {
    let Some(tools) = array_field(tree, 0, "tools") else {
        return Ok(false);
    };
    output.write_char('[')?;
    let mut list = ToolList {
        output,
        emitted: false,
    };
    for index in tree.children(tools) {
        let kind = text_field(tree, index, &["type"]).unwrap_or_default();
        if !matches!(tree.nodes[index].kind, JsonKind::Object) || is_web_search(kind) {
            continue;
        }
        list.function(tree, index, kind)?;
        match kind {
            "namespace" => list.namespace(tree, index)?,
            "tool_search" => list.search(tree, index)?,
            "mcp" | "mcp_toolset" => list.mcp(tree, index)?,
            _ => {}
        }
    }
    list.output.write_char(']')?;
    Ok(list.emitted)
}
