use prodex_mojo_core::MojoError;
use prodex_mojo_core::json::{smart_context_static_prompt_key, smart_context_static_prompt_role};
pub(super) use prodex_mojo_core::smart_context_artifact_ref::ArtifactLineRange as RuntimeSmartContextLineRange;
use prodex_mojo_core::smart_context_artifact_ref::{
    parse_alias_declaration, parse_alias_reference, parse_reference, text_may_contain_artifact_ref,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RuntimeSmartContextArtifactReference {
    pub(super) id: String,
    pub(super) marker: String,
    pub(super) line_range: Option<RuntimeSmartContextLineRange>,
    pub(super) line_ranges: Vec<RuntimeSmartContextLineRange>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct RuntimeSmartContextRehydrationValue {
    pub(super) pointer: String,
    pub(super) references: Vec<RuntimeSmartContextArtifactReference>,
}

#[derive(Clone, Copy)]
enum TextScope {
    All,
    Rehydratable,
}

enum PointerSegment<'a> {
    Field(&'a str),
    Index(usize),
}

fn visit_text<'a>(
    value: &'a Value,
    scope: TextScope,
    path: &mut Vec<PointerSegment<'a>>,
    visitor: &mut impl FnMut(&'a str, &[PointerSegment<'a>]) -> Result<(), MojoError>,
) -> Result<(), MojoError> {
    match value {
        Value::String(text) => visitor(text, path)?,
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                path.push(PointerSegment::Index(index));
                visit_text(item, scope, path, visitor)?;
                path.pop();
            }
        }
        Value::Object(fields) => {
            let rehydratable = matches!(scope, TextScope::Rehydratable);
            if rehydratable
                && let Some(role) = fields.get("role").and_then(Value::as_str)
                && smart_context_static_prompt_role(role)?
            {
                return Ok(());
            }
            for (key, item) in fields {
                if rehydratable && smart_context_static_prompt_key(key)? {
                    continue;
                }
                path.push(PointerSegment::Field(key));
                visit_text(item, scope, path, visitor)?;
                path.pop();
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
    Ok(())
}

fn artifact_tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|ch: char| ch.is_whitespace() || matches!(ch, ')' | ']' | '}'))
        .filter(|token| !token.is_empty())
}

fn artifact_aliases(value: &Value) -> BTreeMap<&str, String> {
    crate::json_boundary::validate_app_json_value_without_wire(value)
        .expect("Smart Context artifact JSON exceeds its bounds");
    let mut aliases = BTreeMap::new();
    visit_text(value, TextScope::All, &mut Vec::new(), &mut |text, _| {
        if text.contains('@') && text.contains('=') {
            for token in artifact_tokens(text) {
                if let Some(alias) = parse_alias_declaration(token)? {
                    aliases
                        .entry(&token[alias.alias_start..alias.alias_end])
                        .or_insert(alias.id);
                }
            }
        }
        Ok(())
    })
    .expect("invalid Smart Context artifact alias");
    aliases
}

fn append_artifact_references(
    text: &str,
    aliases: &BTreeMap<&str, String>,
    references: &mut Vec<RuntimeSmartContextArtifactReference>,
) -> Result<(), MojoError> {
    for token in artifact_tokens(text) {
        if parse_alias_declaration(token)?.is_some() {
            continue;
        }
        let (id, start, end, line_ranges) = if let Some(alias) = parse_alias_reference(token)?
            && let Some(id) = aliases
                .get(&token[alias.alias_start..alias.alias_end])
                .filter(|id| !id.is_empty())
        {
            (
                id.clone(),
                alias.marker_start,
                alias.marker_end,
                alias.line_ranges,
            )
        } else if let Some(reference) = parse_reference(token)? {
            (
                reference.id,
                reference.marker_start,
                reference.marker_end,
                reference.line_ranges,
            )
        } else {
            continue;
        };
        references.push(RuntimeSmartContextArtifactReference {
            id,
            marker: token[start..end].to_owned(),
            line_range: line_ranges.first().copied(),
            line_ranges,
        });
    }
    Ok(())
}

fn json_pointer(path: &[PointerSegment<'_>]) -> String {
    let mut pointer = String::new();
    for segment in path {
        pointer.push('/');
        match segment {
            PointerSegment::Field(field) => {
                for ch in field.chars() {
                    match ch {
                        '~' => pointer.push_str("~0"),
                        '/' => pointer.push_str("~1"),
                        ch => pointer.push(ch),
                    }
                }
            }
            PointerSegment::Index(index) => {
                write!(pointer, "{index}").expect("writing to String cannot fail")
            }
        }
    }
    pointer
}

pub(super) fn runtime_smart_context_collect_rehydratable_artifact_ref_ids(
    value: &Value,
) -> Vec<String> {
    runtime_smart_context_collect_rehydratable_artifact_refs(value)
        .into_iter()
        .map(|reference| reference.id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub(super) fn runtime_smart_context_collect_rehydratable_artifact_refs(
    value: &Value,
) -> Vec<RuntimeSmartContextArtifactReference> {
    let aliases = artifact_aliases(value);
    let mut references = Vec::new();
    visit_text(
        value,
        TextScope::Rehydratable,
        &mut Vec::new(),
        &mut |text, _| {
            if text_may_contain_artifact_ref(text) {
                append_artifact_references(text, &aliases, &mut references)?;
            }
            Ok(())
        },
    )
    .expect("invalid Smart Context artifact reference");
    references
}

pub(super) fn runtime_smart_context_rehydration_values(
    value: &Value,
) -> Vec<RuntimeSmartContextRehydrationValue> {
    let aliases = artifact_aliases(value);
    let mut values = Vec::new();
    visit_text(
        value,
        TextScope::Rehydratable,
        &mut Vec::new(),
        &mut |text, path| {
            let mut references = Vec::new();
            append_artifact_references(text, &aliases, &mut references)?;
            if !references.is_empty() {
                values.push(RuntimeSmartContextRehydrationValue {
                    pointer: json_pointer(path),
                    references,
                });
            }
            Ok(())
        },
    )
    .expect("invalid Smart Context artifact reference");
    values
}

#[cfg(test)]
#[path = "artifact_refs_tests.rs"]
mod tests;
