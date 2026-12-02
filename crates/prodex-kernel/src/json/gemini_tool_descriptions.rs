//! Gemini declaration description overrides for a validated JSON document.

use std::fmt::{self, Write};

use super::tree::{JsonOutput, JsonTree};
use super::{JsonKind, JsonNode};
use crate::KernelError;
use crate::gemini_tooling_policy::{GeminiToolName, gemini_model_uses_gemini3_toolset};

/// Operations over a description catalog, tool-name string, or declaration context.
#[derive(Debug, Clone, Copy)]
#[repr(i64)]
pub enum GeminiToolDescriptionOperation {
    Catalog = 0,
    DescriptionIndex = 1,
    ApplyOverrides = 2,
}

#[derive(Clone, Copy)]
enum Description {
    ReadFile,
    ReadManyFiles,
    Grep,
    ExecCommand,
    WriteFile,
    ApplyPatch,
}

impl Description {
    const CATALOG: [Self; 6] = [
        Self::ReadFile,
        Self::ReadManyFiles,
        Self::Grep,
        Self::ExecCommand,
        Self::WriteFile,
        Self::ApplyPatch,
    ];

    fn for_name(name: &str, max_bytes: usize) -> Result<Option<Self>, KernelError> {
        let name = GeminiToolName::new(name, max_bytes)?;
        // Full names expand aliases. Namespaced tools use only their suffix.
        let label = name
            .aliases()
            .first()
            .copied()
            .unwrap_or_else(|| name.suffix());
        Ok(match label {
            "read_file" => Some(Self::ReadFile),
            "read_many_files" => Some(Self::ReadManyFiles),
            "grep" | "rg" | "rip_grep" => Some(Self::Grep),
            "exec_command" | "run_shell_command" => Some(Self::ExecCommand),
            "write_file" => Some(Self::WriteFile),
            "apply_patch" | "replace" | "edit" => Some(Self::ApplyPatch),
            _ => None,
        })
    }

    fn text(self) -> &'static str {
        match self {
            Self::ReadFile => {
                "Read a file with targeted, surgical ranges. Prefer start_line and end_line when only part of the file is needed."
            }
            Self::ReadManyFiles => {
                "Read multiple files by paths or globs; honor git, Gemini, custom ignore rules, and default heavy-directory excludes."
            }
            Self::Grep => {
                "Search text fast with ripgrep-style behavior. Use this before broad reads when locating symbols or literals."
            }
            Self::ExecCommand => {
                "Run a shell command. Prefer non-interactive commands and continue background sessions until the needed output is available."
            }
            Self::WriteFile => {
                "Write complete file content. Do not use placeholders; preserve unrelated user changes."
            }
            Self::ApplyPatch => {
                "Apply targeted file edits with exact context. Keep edits narrow and use this instead of describing changes. For Add File patches, every content line must start with '+', for example: *** Begin Patch\\n*** Add File: note.txt\\n+hello\\n*** End Patch."
            }
        }
    }

    fn parameter_text(self, key: &str) -> Option<&'static str> {
        match (self, key) {
            (Self::ReadFile, "start_line") => {
                Some("1-based first line to read when a targeted range is enough.")
            }
            (Self::ReadFile, "end_line") => Some("1-based last line to read, inclusive."),
            (Self::Grep, "pattern") => Some("Literal or regex pattern to search for."),
            _ => None,
        }
    }
}

pub fn gemini_tool_description_policy(
    nodes: &[JsonNode<'_>],
    raw: &str,
    operation: GeminiToolDescriptionOperation,
) -> Result<Vec<u8>, KernelError> {
    let tree = JsonTree::new(nodes, raw)?;
    // Decoded names from the caller fit their serialized document. Preserve the
    // byte limit for a typed document with a name larger than its raw span.
    let max_name_bytes = raw.len().div_ceil(16).max(1) * 16;
    let mut output = JsonOutput::default();
    match operation {
        GeminiToolDescriptionOperation::Catalog => {
            output.write_char('[').map_err(capacity_error)?;
            for (index, description) in Description::CATALOG.into_iter().enumerate() {
                if index != 0 {
                    output.write_char(',').map_err(capacity_error)?;
                }
                output.quoted(description.text()).map_err(capacity_error)?;
            }
            output.write_char(']').map_err(capacity_error)?;
        }
        GeminiToolDescriptionOperation::DescriptionIndex => {
            let root = &tree.nodes[0];
            if !matches!(root.kind, JsonKind::String) {
                return Err(KernelError::InvalidInput);
            }
            match Description::for_name(root.text, max_name_bytes)? {
                Some(description) => write!(output, "{}", description as usize),
                None => output.write_str("null"),
            }
            .map_err(capacity_error)?;
        }
        GeminiToolDescriptionOperation::ApplyOverrides => {
            write_declarations(&mut output, &tree, max_name_bytes)?;
        }
    }
    Ok(output.into_bytes())
}

fn write_declarations(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    max_name_bytes: usize,
) -> Result<(), KernelError> {
    let model = tree
        .field(0, &["model"])
        .map(|index| &tree.nodes[index])
        .filter(|node| matches!(node.kind, JsonKind::String))
        .ok_or(KernelError::InvalidInput)?;
    let declarations = tree
        .field(0, &["declarations"])
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Array))
        .ok_or(KernelError::InvalidInput)?;
    if !gemini_model_uses_gemini3_toolset(model.text)? {
        return output
            .write_str(tree.raw_value(declarations))
            .map_err(capacity_error);
    }

    output.write_char('[').map_err(capacity_error)?;
    for (index, declaration) in tree.children(declarations).enumerate() {
        if index != 0 {
            output.write_char(',').map_err(capacity_error)?;
        }
        write_declaration(output, tree, declaration, max_name_bytes)?;
    }
    output.write_char(']').map_err(capacity_error)
}

fn write_declaration(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    index: usize,
    max_name_bytes: usize,
) -> Result<(), KernelError> {
    let name = tree
        .field(index, &["name"])
        .map(|index| &tree.nodes[index])
        .filter(|node| matches!(node.kind, JsonKind::String));
    let description = name
        .map(|node| Description::for_name(node.text, max_name_bytes))
        .transpose()?
        .flatten();
    let Some(description) = description else {
        return output
            .write_str(tree.raw_value(index))
            .map_err(capacity_error);
    };

    let parameters = tree.field(index, &["parameters"]);
    output.write_char('{').map_err(capacity_error)?;
    for field in tree.children(index) {
        let key = tree.nodes[field].key;
        if key == "description" {
            continue;
        }
        write_key(output, key).map_err(capacity_error)?;
        match (Some(field) == parameters, description) {
            (true, Description::ApplyPatch) => {
                write_patch_parameters(output, tree, Some(field), PATCH_PARAMETER_PATH)?;
            }
            (true, Description::ReadFile | Description::Grep) => {
                write_parameters(output, tree, field, description, ParameterLevel::Schema)
                    .map_err(capacity_error)?;
            }
            _ => output
                .write_str(tree.raw_value(field))
                .map_err(capacity_error)?,
        }
        output.write_char(',').map_err(capacity_error)?;
    }
    if matches!(description, Description::ApplyPatch) && parameters.is_none() {
        write_key(output, "parameters").map_err(capacity_error)?;
        write_patch_parameters(output, tree, None, PATCH_PARAMETER_PATH)?;
        output.write_char(',').map_err(capacity_error)?;
    }
    write_key(output, "description").map_err(capacity_error)?;
    output.quoted(description.text()).map_err(capacity_error)?;
    output.write_char('}').map_err(capacity_error)
}

const PATCH_PARAMETER_PATH: &[&str] = &["properties", "input", "description"];

fn write_patch_parameters(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    node: Option<usize>,
    path: &[&str],
) -> Result<(), KernelError> {
    let Some((&key, rest)) = path.split_first() else {
        return output
            .quoted("Full apply_patch grammar string. For Add File, prefix every new file content line with '+'.")
            .map_err(capacity_error);
    };
    if node
        .is_some_and(|index| !matches!(tree.nodes[index].kind, JsonKind::Object | JsonKind::Null))
    {
        return Err(KernelError::InvalidInput);
    }
    let target = node.and_then(|index| tree.field(index, &[key]));
    output.write_char('{').map_err(capacity_error)?;
    for field in node.into_iter().flat_map(|index| tree.children(index)) {
        if Some(field) != target {
            write_key(output, tree.nodes[field].key).map_err(capacity_error)?;
            output
                .write_str(tree.raw_value(field))
                .map_err(capacity_error)?;
            output.write_char(',').map_err(capacity_error)?;
        }
    }
    write_key(output, key).map_err(capacity_error)?;
    write_patch_parameters(output, tree, target, rest)?;
    output.write_char('}').map_err(capacity_error)
}

#[derive(Clone, Copy)]
enum ParameterLevel {
    Schema,
    Properties,
}

fn write_parameters(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    node: usize,
    description: Description,
    level: ParameterLevel,
) -> fmt::Result {
    if !matches!(tree.nodes[node].kind, JsonKind::Object) {
        return output.write_str(tree.raw_value(node));
    }
    output.write_char('{')?;
    for (index, field) in tree.children(node).enumerate() {
        if index != 0 {
            output.write_char(',')?;
        }
        let key = tree.nodes[field].key;
        write_key(output, key)?;
        if matches!(level, ParameterLevel::Schema) && key == "properties" {
            write_parameters(output, tree, field, description, ParameterLevel::Properties)?;
        } else if matches!(level, ParameterLevel::Properties)
            && let Some(text) = description.parameter_text(key)
        {
            write_parameter_property(output, tree, field, text)?;
        } else {
            output.write_str(tree.raw_value(field))?;
        }
    }
    output.write_char('}')
}

fn write_parameter_property(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    node: usize,
    description: &str,
) -> fmt::Result {
    if !matches!(tree.nodes[node].kind, JsonKind::Object)
        || tree.field(node, &["description"]).is_some()
    {
        return output.write_str(tree.raw_value(node));
    }
    output.write_char('{')?;
    for field in tree.children(node) {
        write_key(output, tree.nodes[field].key)?;
        output.write_str(tree.raw_value(field))?;
        output.write_char(',')?;
    }
    write_key(output, "description")?;
    output.quoted(description)?;
    output.write_char('}')
}

fn write_key(output: &mut JsonOutput, key: &str) -> fmt::Result {
    output.quoted(key)?;
    output.write_char(':')
}

fn capacity_error(_: fmt::Error) -> KernelError {
    KernelError::Capacity
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_tool_description_index_bounds_the_normalized_name() {
        let index = |text| {
            let root = JsonNode {
                kind: JsonKind::String,
                first_child: None,
                next_sibling: None,
                parent: None,
                key: "",
                text,
                raw_start: 0,
                raw_length: 0,
            };
            gemini_tool_description_policy(
                &[root],
                "",
                GeminiToolDescriptionOperation::DescriptionIndex,
            )
        };
        assert_eq!(index(" Long.Namespace.Name.Read-File "), Ok(b"0".to_vec()));
        assert_eq!(index("1234567890123456"), Ok(b"null".to_vec()));
        assert_eq!(index("12345678901234567"), Err(KernelError::InvalidInput));
    }
}
