//! Validation, strict-schema normalization, and stable DeepSeek tool selection.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write;

use super::tree::{JsonOutput, JsonTree};
use super::{JsonKind, JsonNode};
use crate::KernelError;
mod wire;

use wire::{canonical_equal, generic_wire, tool_value, value_output};

/// Operations over a canonical Serde context containing input, provider and limit.
#[derive(Debug, Clone, Copy)]
#[repr(i64)]
pub enum DeepSeekFunctionToolOperation {
    ValidateAndDeduplicate = 0,
    StrictSchema = 1,
    Name = 2,
    IsGeneric = 3,
    ObjectName = 4,
    ValidateName = 5,
    ValidateParameters = 6,
    ValidateChoiceName = 7,
    ValidateChoiceTarget = 8,
}

#[derive(Clone, Copy)]
enum Issue {
    Name,
    Parameters,
    StrictDisabled,
    Schema,
    Duplicate,
    ChoiceTarget,
}

struct Context<'a> {
    tree: JsonTree<'a>,
    input: usize,
    label: &'a str,
    limit: u64,
}

impl<'a> Context<'a> {
    fn new(nodes: &'a [JsonNode<'a>], raw: &'a str) -> Result<Self, KernelError> {
        if nodes.len() > i64::MAX as usize / 128 {
            return Err(KernelError::InvalidInput);
        }
        let tree = JsonTree::new(nodes, raw)?;
        let input = tree.field(0, &["input"]).ok_or(KernelError::InvalidInput)?;
        let label = string_at(&tree, tree.field(0, &["provider_label"]))
            .ok_or(KernelError::InvalidInput)?;
        let limit = tree
            .field(0, &["max_name_bytes"])
            .map(|index| tree.raw_value(index))
            .filter(|text| text.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|text| text.parse().ok())
            .ok_or(KernelError::InvalidInput)?;
        Ok(Self {
            tree,
            input,
            label,
            limit,
        })
    }

    fn error(&self, issue: Issue, name: &str) -> Result<Vec<u8>, KernelError> {
        let mut output = JsonOutput::default();
        let render = |output: &mut JsonOutput| -> std::fmt::Result {
            output.write_str(r#"{"error":""#)?;
            output.escaped(self.label)?;
            let template = match issue {
                Issue::Name => None,
                Issue::Parameters => Some((" function tool `", "` parameters must be an object")),
                Issue::StrictDisabled => Some((
                    " strict function tool `",
                    "` requires deepseek.strict_tools=true",
                )),
                Issue::Schema => Some((" strict tool schema `", "` could not be normalized")),
                Issue::Duplicate => {
                    Some((" function tool name `", "` is duplicated after translation"))
                }
                Issue::ChoiceTarget => Some((
                    " named tool_choice `",
                    "` does not match any translated function tool",
                )),
            };
            if let Some((prefix, suffix)) = template {
                output.write_str(prefix)?;
                output.escaped(name)?;
                output.write_str(suffix)?;
            } else {
                write!(
                    output,
                    " function tool names must use only letters, numbers, underscores, or dashes and be at most {} bytes",
                    self.limit
                )?;
            }
            output.write_str(r#""}"#)
        };
        render(&mut output).map_err(|_| KernelError::Capacity)?;
        Ok(output.into_bytes())
    }
}

fn valid_name(name: &str, limit: u64) -> bool {
    !name.is_empty()
        && name.len() as u64 <= limit
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn string_at<'a>(tree: &JsonTree<'a>, index: Option<usize>) -> Option<&'a str> {
    let node = &tree.nodes[index?];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn function_name(tree: &JsonTree<'_>, tool: usize) -> Option<usize> {
    tree.field(tree.field(tool, &["function"])?, &["name"])
        .filter(|&name| matches!(tree.nodes[name].kind, JsonKind::String))
}

fn parameters(tree: &JsonTree<'_>, tool: usize) -> Option<usize> {
    tree.field(tree.field(tool, &["function"])?, &["parameters"])
}

fn wrong_parameters(tree: &JsonTree<'_>, tool: usize) -> bool {
    parameters(tree, tool).is_some_and(|index| !matches!(tree.nodes[index].kind, JsonKind::Object))
}

fn deduplicate(context: &Context<'_>, strict: bool) -> Result<Vec<u8>, KernelError> {
    let tree = &context.tree;
    if !matches!(tree.nodes[context.input].kind, JsonKind::Array) {
        return Err(KernelError::InvalidInput);
    }
    let count = tree.children(context.input).count();
    let mut tools: Vec<Option<Cow<'_, str>>> = Vec::new();
    tools
        .try_reserve_exact(count)
        .map_err(|_| KernelError::Capacity)?;
    let mut kept: HashMap<&str, usize> = HashMap::new();
    kept.try_reserve(count).map_err(|_| KernelError::Capacity)?;

    for tool in tree.children(context.input) {
        let name = string_at(tree, function_name(tree, tool));
        if let Some(name) = name {
            if !valid_name(name, context.limit) {
                return context.error(Issue::Name, name);
            }
            if wrong_parameters(tree, tool) {
                return context.error(Issue::Parameters, name);
            }
            let active_strict = tree
                .field(tool, &["function"])
                .and_then(|index| tree.field(index, &["strict"]))
                .is_some_and(|index| matches!(tree.nodes[index].kind, JsonKind::True));
            if active_strict && !strict {
                return context.error(Issue::StrictDisabled, name);
            }
        }
        let value = match tool_value(tree, tool, strict && name.is_some()) {
            Err(KernelError::InvalidInput) => {
                return context.error(Issue::Schema, name.unwrap_or_default());
            }
            result => result?,
        };
        if let Some(name) = name {
            if let Some(&index) = kept.get(name) {
                let earlier = tools[index].as_deref().ok_or(KernelError::InvalidOutput)?;
                if canonical_equal(&value, earlier) || generic_wire(&value) {
                    continue;
                }
                if !generic_wire(earlier) {
                    return context.error(Issue::Duplicate, name);
                }
                tools[index] = None;
            }
            kept.insert(name, tools.len());
        }
        tools.push(Some(value));
    }
    let mut output = JsonOutput::default();
    let render = |output: &mut JsonOutput| -> std::fmt::Result {
        output.write_str(r#"{"value":["#)?;
        for (index, tool) in tools.into_iter().flatten().enumerate() {
            if index > 0 {
                output.write_char(',')?;
            }
            output.write_str(&tool)?;
        }
        output.write_str("]}")
    };
    render(&mut output).map_err(|_| KernelError::Capacity)?;
    Ok(output.into_bytes())
}

/// Returns the selected value or the provider diagnostic as JSON.
pub fn deepseek_function_tool_policy(
    nodes: &[JsonNode<'_>],
    raw: &str,
    operation: DeepSeekFunctionToolOperation,
    strict: bool,
) -> Result<Vec<u8>, KernelError> {
    use DeepSeekFunctionToolOperation as Operation;

    let context = Context::new(nodes, raw)?;
    let tree = &context.tree;
    let input = context.input;
    let name = function_name(tree, input);
    match operation {
        Operation::ValidateAndDeduplicate => return deduplicate(&context, strict),
        Operation::StrictSchema => {
            return match tool_value(tree, input, true) {
                Ok(value) => value_output(&value),
                Err(KernelError::InvalidInput) => {
                    context.error(Issue::Schema, string_at(tree, name).unwrap_or("function"))
                }
                Err(error) => Err(error),
            };
        }
        Operation::Name => return value_output(name.map_or("null", |index| tree.raw_value(index))),
        Operation::IsGeneric => {
            let generic = generic_wire(tree.raw_value(input));
            return value_output(if generic { "true" } else { "false" });
        }
        Operation::ObjectName => {
            let selected = tree
                .field(input, &["name"])
                .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::String))
                .or(name)
                .filter(|&index| !tree.nodes[index].text.trim().is_empty());
            return value_output(selected.map_or("null", |index| tree.raw_value(index)));
        }
        Operation::ValidateName => {
            let name = string_at(tree, Some(input)).ok_or(KernelError::InvalidInput)?;
            if !valid_name(name, context.limit) {
                return context.error(Issue::Name, name);
            }
        }
        Operation::ValidateParameters => {
            if wrong_parameters(tree, input) {
                let name = string_at(tree, tree.field(0, &["name"])).unwrap_or_default();
                return context.error(Issue::Parameters, name);
            }
        }
        Operation::ValidateChoiceName => {
            if let Some(name) = string_at(tree, name)
                && !valid_name(name, context.limit)
            {
                return context.error(Issue::Name, name);
            }
        }
        Operation::ValidateChoiceTarget => {
            let name = tree
                .field(input, &["tool_choice"])
                .and_then(|choice| function_name(tree, choice));
            if let Some(name) = string_at(tree, name) {
                let found = tree.field(input, &["names"]).is_some_and(|names| {
                    tree.children(names)
                        .any(|candidate| string_at(tree, Some(candidate)) == Some(name))
                });
                if !found {
                    return context.error(Issue::ChoiceTarget, name);
                }
            }
        }
    }
    value_output("null")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn function_tool_policy_rejects_invalid_context() {
        let root = JsonNode {
            kind: JsonKind::Object,
            first_child: None,
            next_sibling: None,
            parent: None,
            key: "",
            text: "",
            raw_start: 0,
            raw_length: 2,
        };
        assert_eq!(
            deepseek_function_tool_policy(
                &[root],
                "{}",
                DeepSeekFunctionToolOperation::Name,
                false
            ),
            Err(KernelError::InvalidInput)
        );
    }

    #[test]
    fn generic_schema_and_signed_zero_comparisons_preserve_raw_spelling() {
        assert!(generic_wire(
            r#"{"function":{"parameters":{"additionalProperties":true}}}"#
        ));
        assert!(!generic_wire(
            r#"{"function":{"parameters":{"additionalProperties":true,"required":null}}}"#
        ));
        assert!(canonical_equal(r#"{"enum":[-0.0]}"#, r#"{"enum":[0.0]}"#));
        assert!(!canonical_equal(r#"{"enum":[0]}"#, r#"{"enum":[0.0]}"#));
        assert!(!canonical_equal(
            r#"{"description":"-0.0"}"#,
            r#"{"description":"0.0"}"#
        ));
    }

    #[test]
    fn function_name_accepts_only_nonempty_bounded_ascii_names() {
        assert!(valid_name("Lookup_09-test", 14));
        assert!(!valid_name("", 14));
        assert!(!valid_name("bad.name", 14));
        assert!(!valid_name("héllo", 14));
        assert!(!valid_name("Lookup_09-tests", 14));
    }
}
