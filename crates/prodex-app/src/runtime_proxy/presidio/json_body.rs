//! Bounded selection for Presidio JSON inspection and masking.

use prodex_domain::{FindingKind, InspectionCoverage};
use redaction::{SensitiveKeyKind, redaction_sensitive_key_kind};
use serde_json::Value;
use std::error::Error;
use std::fmt;

pub(super) const MAX_PRESIDIO_JSON_DEPTH: usize = 32;
const MAX_PRESIDIO_JSON_VALUES: usize = 256;
pub(super) const MAX_PRESIDIO_JSON_TEXT_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PresidioJsonString {
    pub path: String,
    pub text: String,
    pub sensitive_kind: Option<FindingKind>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PresidioJsonContent {
    pub values: Vec<PresidioJsonString>,
    pub coverage: InspectionCoverage,
    slots: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PresidioJsonContentError {
    TooDeep,
    TooManyValues,
    TextBudgetExhausted,
    ApplicationJsonLimit,
    ReplacementMismatch,
}

impl fmt::Display for PresidioJsonContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooDeep | Self::TooManyValues | Self::TextBudgetExhausted => {
                "request content exceeds inspection limits"
            }
            Self::ApplicationJsonLimit => "request exceeds application JSON validation limits",
            Self::ReplacementMismatch => "JSON inspection replacement count or target changed",
        })
    }
}

impl Error for PresidioJsonContentError {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InspectMode {
    SchemaOnly,
    DirectStrings,
    AllStrings,
}

#[derive(Default)]
struct JsonInspection {
    values: Vec<PresidioJsonString>,
    slots: Vec<usize>,
    path: String,
    next_node: usize,
    text_bytes: usize,
    partial: bool,
}

pub(super) fn collect_json_content(
    value: &Value,
) -> Result<PresidioJsonContent, PresidioJsonContentError> {
    crate::json_boundary::validate_app_json_value_without_wire(value)
        .map_err(|_| PresidioJsonContentError::ApplicationJsonLimit)?;
    let mut inspection = JsonInspection {
        path: "$".to_owned(),
        ..JsonInspection::default()
    };
    inspection.visit(value, InspectMode::SchemaOnly, None, 0)?;
    let coverage = if inspection.values.is_empty() {
        InspectionCoverage::Unsupported
    } else if inspection.partial {
        InspectionCoverage::Partial
    } else {
        InspectionCoverage::Full
    };
    Ok(PresidioJsonContent {
        values: inspection.values,
        coverage,
        slots: inspection.slots,
    })
}

impl JsonInspection {
    fn visit(
        &mut self,
        value: &Value,
        mode: InspectMode,
        sensitive: Option<FindingKind>,
        depth: usize,
    ) -> Result<(), PresidioJsonContentError> {
        if depth > MAX_PRESIDIO_JSON_DEPTH {
            return Err(PresidioJsonContentError::TooDeep);
        }
        let slot = self.next_node;
        self.next_node += 1;
        let path_len = self.path.len();
        match value {
            Value::String(text) if mode != InspectMode::SchemaOnly => {
                if self.values.len() >= MAX_PRESIDIO_JSON_VALUES {
                    return Err(PresidioJsonContentError::TooManyValues);
                }
                if text.len() > MAX_PRESIDIO_JSON_TEXT_BYTES - self.text_bytes {
                    return Err(PresidioJsonContentError::TextBudgetExhausted);
                }
                self.text_bytes += text.len();
                self.values.push(PresidioJsonString {
                    path: self.path.clone(),
                    text: text.clone(),
                    sensitive_kind: sensitive,
                });
                self.slots.push(slot);
            }
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    self.path.push('[');
                    self.path.push_str(&index.to_string());
                    self.path.push(']');
                    self.visit(item, mode, sensitive, depth + 1)?;
                    self.path.truncate(path_len);
                }
            }
            Value::Object(fields) => {
                let skip_tools = path_len == 1
                    || fields.get("role").and_then(Value::as_str) == Some("developer");
                for (key, item) in fields {
                    if skip_tools && key == "tools" {
                        self.next_node += count_nodes(item);
                        continue;
                    }
                    if unsupported_modality(key) && !item.is_null() {
                        self.partial = true;
                        self.next_node += count_nodes(item);
                        continue;
                    }
                    let field_mode = match key.as_str() {
                        "arguments" | "output" => InspectMode::AllStrings,
                        "content" | "input" | "instructions" | "prompt" | "text" => {
                            InspectMode::DirectStrings
                        }
                        _ => InspectMode::SchemaOnly,
                    };
                    let child_mode = if mode == InspectMode::AllStrings {
                        InspectMode::AllStrings
                    } else {
                        field_mode
                    };
                    if field_mode != InspectMode::SchemaOnly {
                        self.path.push('.');
                        self.path.push_str(key);
                    } else if mode == InspectMode::AllStrings {
                        self.path.push_str(".*");
                    } else if !item.is_null() && !known_protocol_metadata(key) {
                        self.partial = true;
                    }
                    let child_sensitive = redaction_sensitive_key_kind(key)
                        .map(|kind| match kind {
                            SensitiveKeyKind::PrivateKey => FindingKind::PrivateKey,
                            SensitiveKeyKind::ApiKey => FindingKind::ApiKey,
                            SensitiveKeyKind::AccessToken => FindingKind::AccessToken,
                            SensitiveKeyKind::Password => FindingKind::Password,
                        })
                        .or(sensitive);
                    self.visit(item, child_mode, child_sensitive, depth + 1)?;
                    self.path.truncate(path_len);
                }
            }
            Value::String(_) | Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
        Ok(())
    }
}

// Skipped values still occupy preorder slots in the later replacement pass.
fn count_nodes(value: &Value) -> usize {
    1 + match value {
        Value::Array(items) => items.iter().map(count_nodes).sum::<usize>(),
        Value::Object(fields) => fields.values().map(count_nodes).sum::<usize>(),
        Value::String(_) | Value::Null | Value::Bool(_) | Value::Number(_) => 0,
    }
}

fn known_protocol_metadata(key: &str) -> bool {
    matches!(
        key,
        "background"
            | "call_id"
            | "conversation"
            | "id"
            | "include"
            | "max_completion_tokens"
            | "max_output_tokens"
            | "model"
            | "name"
            | "parallel_tool_calls"
            | "previous_response_id"
            | "prompt_cache_key"
            | "reasoning"
            | "response_format"
            | "role"
            | "server_label"
            | "service_tier"
            | "store"
            | "stream"
            | "temperature"
            | "top_k"
            | "top_p"
            | "truncation"
            | "type"
            | "user"
            | "verbosity"
    )
}

fn unsupported_modality(key: &str) -> bool {
    matches!(
        key,
        "audio"
            | "audio_url"
            | "file"
            | "image"
            | "image_url"
            | "input_audio"
            | "input_file"
            | "input_image"
            | "video"
    )
}

pub(super) fn replace_json_string_values<'a>(
    value: &mut serde_json::Value,
    content: &PresidioJsonContent,
    values: &mut impl Iterator<Item = &'a str>,
) -> Result<(), PresidioJsonContentError> {
    let replacements = values.take(content.slots.len() + 1).collect::<Vec<_>>();
    if replacements.len() != content.slots.len() {
        return Err(PresidioJsonContentError::ReplacementMismatch);
    }
    let mut slots = content.slots.iter().copied().zip(replacements).peekable();
    apply_json_string_slots(value, &mut 0, &mut slots)?;
    if slots.next().is_some() {
        return Err(PresidioJsonContentError::ReplacementMismatch);
    }
    Ok(())
}

// Slots follow the same preorder as the inspection walk.
fn apply_json_string_slots<'a>(
    value: &mut serde_json::Value,
    index: &mut usize,
    slots: &mut std::iter::Peekable<impl Iterator<Item = (usize, &'a str)>>,
) -> Result<(), PresidioJsonContentError> {
    if slots.peek().is_some_and(|(slot, _)| slot == index) {
        let serde_json::Value::String(text) = value else {
            return Err(PresidioJsonContentError::ReplacementMismatch);
        };
        if let Some((_, replacement)) = slots.next() {
            *text = replacement.to_string();
        }
    }
    *index += 1;
    match value {
        serde_json::Value::Array(items) => {
            for item in items {
                apply_json_string_slots(item, index, slots)?;
            }
        }
        serde_json::Value::Object(fields) => {
            for item in fields.values_mut() {
                apply_json_string_slots(item, index, slots)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn presidio_json_value_separator(values: &[PresidioJsonString]) -> String {
    let mut separator = "\u{e000}PRODEX_PRESIDIO_VALUE\u{e001}".to_string();
    while values.iter().any(|value| value.text.contains(&separator)) {
        separator.push('\u{e002}');
    }
    separator
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspection_accepts_exact_depth_value_and_text_limits() {
        let mut deep = serde_json::json!("bounded");
        for _ in 0..MAX_PRESIDIO_JSON_DEPTH {
            deep = serde_json::json!({"input": deep});
        }
        assert_eq!(collect_json_content(&deep).unwrap().values.len(), 1);
        let many = serde_json::json!({"input": vec!["bounded"; MAX_PRESIDIO_JSON_VALUES]});
        assert_eq!(
            collect_json_content(&many).unwrap().values.len(),
            MAX_PRESIDIO_JSON_VALUES
        );
        let text = serde_json::json!({"input": "x".repeat(MAX_PRESIDIO_JSON_TEXT_BYTES)});
        assert_eq!(
            collect_json_content(&text).unwrap().values[0].text.len(),
            MAX_PRESIDIO_JSON_TEXT_BYTES
        );
    }

    #[test]
    fn replacement_rejects_count_changes_before_mutation() {
        let original = serde_json::json!({"input": ["first", "second"]});
        let content = collect_json_content(&original).unwrap();
        for replacements in [vec!["masked"], vec!["masked", "masked", "extra"]] {
            let mut request = original.clone();
            assert_eq!(
                replace_json_string_values(&mut request, &content, &mut replacements.into_iter()),
                Err(PresidioJsonContentError::ReplacementMismatch)
            );
            assert_eq!(request, original);
        }
    }

    #[test]
    fn replacement_targets_match_collected_slots_through_opaque_root_objects() {
        let mut request = serde_json::json!({
            "a": {"tools": {"content": "not inspected"}},
            "input": "user@example.com",
        });
        let content = collect_json_content(&request).unwrap();
        assert_eq!(
            content
                .values
                .iter()
                .map(|value| value.text.as_str())
                .collect::<Vec<_>>(),
            ["user@example.com"]
        );
        replace_json_string_values(&mut request, &content, &mut ["<redacted>"].into_iter())
            .unwrap();
        assert_eq!(
            request,
            serde_json::json!({
                "a": {"tools": {"content": "not inspected"}},
                "input": "<redacted>",
            })
        );
    }

    #[test]
    fn walker_preserves_sensitive_kinds_while_hiding_argument_paths() {
        let mut request = serde_json::json!({
            "input": [{
                "arguments": {
                    "private-key": {"arbitrary": ["fixture key"]},
                    "token_credential_value": {"text": "fixture token"}
                },
                "role": "developer",
                "tools": {"input": "developer schema"}
            }],
            "tools": {"input": "root schema"}
        });
        let content = collect_json_content(&request).unwrap();
        assert_eq!(content.coverage, InspectionCoverage::Full);
        assert_eq!(
            content
                .values
                .iter()
                .map(|value| (value.path.as_str(), value.sensitive_kind))
                .collect::<Vec<_>>(),
            [
                ("$.input[0].arguments.*.*[0]", Some(FindingKind::PrivateKey)),
                (
                    "$.input[0].arguments.*.text",
                    Some(FindingKind::AccessToken)
                ),
            ]
        );
        replace_json_string_values(
            &mut request,
            &content,
            &mut ["<fixture-key>", "<fixture-token>"].into_iter(),
        )
        .unwrap();
        assert_eq!(
            request["input"][0]["arguments"]["private-key"]["arbitrary"][0],
            "<fixture-key>"
        );
        assert_eq!(
            request["input"][0]["arguments"]["token_credential_value"]["text"],
            "<fixture-token>"
        );
        assert_eq!(request["input"][0]["tools"]["input"], "developer schema");
        assert_eq!(request["tools"]["input"], "root schema");
    }

    #[test]
    fn walker_reports_unsupported_when_no_strings_are_eligible() {
        for value in [
            Value::Null,
            serde_json::json!("plain root"),
            serde_json::json!([]),
            serde_json::json!({}),
            serde_json::json!({"opaque": "fixture"}),
        ] {
            let content = collect_json_content(&value).unwrap();
            assert_eq!(content.coverage, InspectionCoverage::Unsupported);
            assert!(content.values.is_empty());
        }
    }

    #[test]
    fn walker_inspects_supported_nested_fields_without_retaining_argument_keys() {
        let value = serde_json::json!({
            "model": "example-model",
            "input": [{
                "arguments": {
                    "customer_email": "user@example.com",
                    "nested": ["token-value"]
                }
            }]
        });

        let content = collect_json_content(&value).unwrap();

        assert_eq!(content.coverage, InspectionCoverage::Full);
        assert_eq!(content.values.len(), 2);
        assert!(content.values.iter().all(|value| value.path.contains(".*")));
        assert!(
            content
                .values
                .iter()
                .all(|value| !value.path.contains("customer_email"))
        );
    }

    #[test]
    fn walker_downgrades_known_content_with_opaque_fields() {
        let value = serde_json::json!({
            "model": "example-model",
            "input": "inspect me",
            "opaque": {"secret": "must not be treated as covered"}
        });

        let content = collect_json_content(&value).unwrap();

        assert_eq!(content.coverage, InspectionCoverage::Partial);
        assert_eq!(
            content
                .values
                .iter()
                .map(|value| value.text.as_str())
                .collect::<Vec<_>>(),
            ["inspect me"]
        );
    }

    #[test]
    fn walker_reports_unsupported_modalities_and_depth_limits() {
        for value in [
            serde_json::json!({
                "input": "inspect me",
                "input_image": {"url": "https://example.com/synthetic.png"}
            }),
            serde_json::json!({"input": "inspect me", "input_audio": "synthetic-audio"}),
            serde_json::json!({"input": "inspect me", "input_file": "synthetic-file"}),
        ] {
            let content = collect_json_content(&value).unwrap();
            assert_eq!(content.coverage, InspectionCoverage::Partial);
        }

        let mut value = serde_json::json!("deep");
        for _ in 0..=MAX_PRESIDIO_JSON_DEPTH {
            value = serde_json::json!({"input": value});
        }
        assert_eq!(
            collect_json_content(&value).unwrap_err(),
            PresidioJsonContentError::TooDeep
        );
    }

    #[test]
    fn walker_preserves_codex_audio_payload_and_protocol_metadata() {
        let audio_url = "data:audio/wav;base64,AAAA";
        let mut request = serde_json::json!({
            "input": [{
                "type": "message",
                "role": "user",
                "content": [
                    {"type": "input_text", "text": "user@example.com"},
                    {"type": "input_audio", "audio_url": audio_url},
                ],
            }],
        });

        let content = collect_json_content(&request).unwrap();
        assert_eq!(content.coverage, InspectionCoverage::Partial);
        assert_eq!(
            content
                .values
                .iter()
                .map(|value| value.text.as_str())
                .collect::<Vec<_>>(),
            ["user@example.com"]
        );

        replace_json_string_values(&mut request, &content, &mut ["<redacted>"].into_iter())
            .unwrap();
        assert_eq!(request["input"][0]["type"], "message");
        assert_eq!(request["input"][0]["role"], "user");
        assert_eq!(request["input"][0]["content"][0]["type"], "input_text");
        assert_eq!(request["input"][0]["content"][0]["text"], "<redacted>");
        assert_eq!(request["input"][0]["content"][1]["type"], "input_audio");
        assert_eq!(request["input"][0]["content"][1]["audio_url"], audio_url);
    }

    #[test]
    fn walker_bounds_value_count_and_total_text() {
        let values = vec![serde_json::json!({"text": "bounded"}); MAX_PRESIDIO_JSON_VALUES + 1];
        assert_eq!(
            collect_json_content(&serde_json::Value::Array(values)).unwrap_err(),
            PresidioJsonContentError::TooManyValues
        );

        let oversized = "x".repeat(MAX_PRESIDIO_JSON_TEXT_BYTES + 1);
        assert_eq!(
            collect_json_content(&serde_json::json!({"input": oversized})).unwrap_err(),
            PresidioJsonContentError::TextBudgetExhausted
        );
    }

    #[test]
    fn walker_skips_tool_schemas_but_not_user_content() {
        let tools = (0..=MAX_PRESIDIO_JSON_VALUES)
            .map(|index| {
                serde_json::json!({
                    "parameters": {"properties": {"input": {"description": format!("schema {index}")}}}
                })
            })
            .collect::<Vec<_>>();
        let mut request = serde_json::json!({
            "input": [
                {"role": "developer", "tools": tools.clone()},
                {"role": "user", "content": {"tools": {"content": "user@example.com"}}}
            ],
            "tools": tools,
        });
        let content = collect_json_content(&request).unwrap();

        assert!(
            content
                .values
                .iter()
                .any(|value| value.text == "user@example.com")
        );
        assert!(
            content
                .values
                .iter()
                .all(|value| !value.text.starts_with("schema "))
        );

        let redacted = content
            .values
            .iter()
            .map(|value| {
                if value.text == "user@example.com" {
                    "<redacted>"
                } else {
                    value.text.as_str()
                }
            })
            .collect::<Vec<_>>();
        replace_json_string_values(&mut request, &content, &mut redacted.into_iter()).unwrap();
        assert_eq!(
            request["input"][1]["content"]["tools"]["content"],
            "<redacted>"
        );
        assert_eq!(
            request["input"][0]["tools"][0]["parameters"]["properties"]["input"]["description"],
            "schema 0"
        );
        assert_eq!(
            request["tools"][0]["parameters"]["properties"]["input"]["description"],
            "schema 0"
        );
    }
}
