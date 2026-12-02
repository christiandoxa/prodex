//! Replay item classification and emission policy for stored history.

use crate::KernelError;

#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeepSeekReplayItemKind {
    Text = 0,
    Call = 1,
    Output = 2,
    McpCall = 3,
    Reasoning = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeepSeekReplayItemFacts {
    pub replayed_call: bool,
    pub replayed_output: bool,
    /// Bits 0..3 indicate the presence of output, content, result, and error.
    pub output_field_mask: u8,
    pub text_blank: bool,
    pub text_duplicate: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeepSeekReplayItemAction {
    pub stream: bool,
    pub emit_output: bool,
}

pub fn deepseek_replay_item_kind(
    item_type: Option<&str>,
) -> Result<DeepSeekReplayItemKind, KernelError> {
    use DeepSeekReplayItemKind::*;
    Ok(match item_type {
        Some("reasoning") => Reasoning,
        Some("mcp_call") => McpCall,
        Some("function_call" | "custom_tool_call" | "local_shell_call") => Call,
        Some(
            "function_call_output"
            | "custom_tool_call_output"
            | "mcp_tool_result"
            | "mcp_call_output",
        ) => Output,
        _ => Text,
    })
}

/// Returns None when a previously seen item or blank text should be omitted.
pub fn deepseek_replay_item_action(
    kind: DeepSeekReplayItemKind,
    facts: DeepSeekReplayItemFacts,
) -> Result<Option<DeepSeekReplayItemAction>, KernelError> {
    use DeepSeekReplayItemKind::*;
    if facts.output_field_mask > 15 {
        return Err(KernelError::InvalidInput);
    }

    let emit_call = !matches!(kind, Call | McpCall) || !facts.replayed_call;
    let emit_output = kind == McpCall && facts.output_field_mask != 0 && !facts.replayed_output;
    let include = match kind {
        Text => !facts.text_blank && !facts.text_duplicate,
        Call | McpCall => emit_call || emit_output,
        Output => !facts.replayed_output,
        Reasoning => true,
    };
    Ok(include.then_some(DeepSeekReplayItemAction {
        stream: emit_call,
        emit_output,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_item_classifies_call_output_and_text_exactly() {
        for (kind, expected) in [
            (None, DeepSeekReplayItemKind::Text),
            (Some(""), DeepSeekReplayItemKind::Text),
            (Some("mcp_call"), DeepSeekReplayItemKind::McpCall),
            (Some("reasoning"), DeepSeekReplayItemKind::Reasoning),
            (Some("function_call"), DeepSeekReplayItemKind::Call),
            (Some("custom_tool_call"), DeepSeekReplayItemKind::Call),
            (Some("local_shell_call"), DeepSeekReplayItemKind::Call),
            (Some("function_call_output"), DeepSeekReplayItemKind::Output),
            (
                Some("custom_tool_call_output"),
                DeepSeekReplayItemKind::Output,
            ),
            (Some("mcp_tool_result"), DeepSeekReplayItemKind::Output),
            (Some("mcp_call_output"), DeepSeekReplayItemKind::Output),
            (Some("mcp_call_output_東京"), DeepSeekReplayItemKind::Text),
            (Some("message"), DeepSeekReplayItemKind::Text),
        ] {
            assert_eq!(
                deepseek_replay_item_kind(kind).unwrap(),
                expected,
                "{kind:?}"
            );
        }
    }

    #[test]
    fn replay_item_actions_preserve_mcp_output_and_deduplication() {
        let facts = DeepSeekReplayItemFacts {
            replayed_call: false,
            replayed_output: false,
            output_field_mask: 0,
            text_blank: false,
            text_duplicate: false,
        };
        let stream = Some(DeepSeekReplayItemAction {
            stream: true,
            emit_output: false,
        });
        let only_output = Some(DeepSeekReplayItemAction {
            stream: false,
            emit_output: true,
        });
        let both = Some(DeepSeekReplayItemAction {
            stream: true,
            emit_output: true,
        });
        assert_eq!(
            deepseek_replay_item_action(DeepSeekReplayItemKind::Text, facts),
            Ok(stream)
        );
        assert_eq!(
            deepseek_replay_item_action(DeepSeekReplayItemKind::Call, facts),
            Ok(stream)
        );
        assert_eq!(
            deepseek_replay_item_action(DeepSeekReplayItemKind::Output, facts),
            Ok(stream)
        );
        for kind in [
            DeepSeekReplayItemKind::Text,
            DeepSeekReplayItemKind::Call,
            DeepSeekReplayItemKind::Output,
            DeepSeekReplayItemKind::McpCall,
        ] {
            let replayed = DeepSeekReplayItemFacts {
                replayed_call: true,
                replayed_output: true,
                text_duplicate: true,
                ..facts
            };
            assert_eq!(
                deepseek_replay_item_action(kind, replayed),
                Ok(None),
                "{kind:?}"
            );
        }
        assert_eq!(
            deepseek_replay_item_action(
                DeepSeekReplayItemKind::Text,
                DeepSeekReplayItemFacts {
                    text_blank: true,
                    ..facts
                },
            ),
            Ok(None)
        );
        assert_eq!(
            deepseek_replay_item_action(
                DeepSeekReplayItemKind::McpCall,
                DeepSeekReplayItemFacts {
                    output_field_mask: 1,
                    ..facts
                },
            ),
            Ok(both)
        );
        assert_eq!(
            deepseek_replay_item_action(
                DeepSeekReplayItemKind::McpCall,
                DeepSeekReplayItemFacts {
                    replayed_call: true,
                    output_field_mask: 8,
                    ..facts
                },
            ),
            Ok(only_output)
        );
        assert_eq!(
            deepseek_replay_item_action(
                DeepSeekReplayItemKind::McpCall,
                DeepSeekReplayItemFacts {
                    replayed_output: true,
                    output_field_mask: 3,
                    ..facts
                },
            ),
            Ok(stream)
        );
        assert_eq!(
            deepseek_replay_item_action(
                DeepSeekReplayItemKind::McpCall,
                DeepSeekReplayItemFacts {
                    replayed_call: true,
                    replayed_output: true,
                    output_field_mask: 15,
                    ..facts
                },
            ),
            Ok(None)
        );
    }

    #[test]
    fn replay_item_rejects_mask_bits_outside_output_fields() {
        let facts = DeepSeekReplayItemFacts {
            replayed_call: true,
            replayed_output: false,
            output_field_mask: 16,
            text_blank: false,
            text_duplicate: false,
        };
        assert_eq!(
            deepseek_replay_item_action(DeepSeekReplayItemKind::McpCall, facts),
            Err(KernelError::InvalidInput),
        );
    }
}
