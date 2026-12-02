//! Anthropic SSE event dispatch, finish reasons, and web search completion.

use crate::KernelError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnthropicStreamFacts<'a> {
    pub event_type: Option<&'a str>,
    pub block_present: bool,
    pub block_type: Option<&'a str>,
    pub block_name: Option<&'a str>,
    pub delta_type: Option<&'a str>,
    pub ignored_block: bool,
    pub active_web_search: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnthropicStreamAction {
    Ignore,
    MessageStart,
    StartToolUse,
    StartWebSearch,
    WebSearchResult,
    MissingBlock,
    MissingBlockType,
    DeltaText,
    DeltaArguments,
    DeltaThinking,
    DeltaSearchInput,
    MissingDeltaType,
    MessageDelta,
    MessageStop,
    Error,
    BlockStop,
}

/// Select the first exact data field and remove at most one trailing CR.
pub fn anthropic_stream_data_line(event: &str) -> Result<Option<&str>, KernelError> {
    Ok(event.split('\n').find_map(|line| {
        // A final unterminated line may also end in a CR.
        line.strip_suffix('\r')
            .unwrap_or(line)
            .strip_prefix("data: ")
    }))
}

/// Dispatch a native stream event using its parsed block and delta facts.
pub fn anthropic_stream_action(
    facts: AnthropicStreamFacts<'_>,
) -> Result<AnthropicStreamAction, KernelError> {
    use AnthropicStreamAction::*;
    Ok(match facts.event_type {
        Some("message_start") => MessageStart,
        Some("content_block_start") if !facts.block_present => MissingBlock,
        Some("content_block_start") => match facts.block_type {
            None => MissingBlockType,
            Some("tool_use") => StartToolUse,
            Some("server_tool_use") if facts.block_name == Some("web_search") => StartWebSearch,
            Some("web_search_tool_result") => WebSearchResult,
            Some(_) => Ignore,
        },
        Some("content_block_delta") if facts.ignored_block => Ignore,
        Some("content_block_delta") if facts.active_web_search => match facts.delta_type {
            Some("input_json_delta") => DeltaSearchInput,
            _ => Ignore,
        },
        Some("content_block_delta") => match facts.delta_type {
            None => MissingDeltaType,
            Some("text_delta") => DeltaText,
            Some("input_json_delta") => DeltaArguments,
            Some("thinking_delta") => DeltaThinking,
            Some(_) => Ignore,
        },
        Some("message_delta") => MessageDelta,
        Some("message_stop") => MessageStop,
        Some("error") => Error,
        Some("content_block_stop") => BlockStop,
        _ => Ignore,
    })
}

/// Absent input stays absent; an unknown finish reason is a normal stop.
pub fn anthropic_stream_finish_reason(
    reason: Option<&str>,
) -> Result<Option<&'static str>, KernelError> {
    Ok(reason.map(|reason| match reason {
        "tool_use" => "tool_calls",
        "max_tokens" => "length",
        _ => "stop",
    }))
}

/// Ordered, borrowed web-search facts from the host's BTreeMap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnthropicWebSearchEntry<'a> {
    pub id: &'a str,
    pub done: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnthropicWebSearchChoice {
    /// Position into the original ordered entry slice, not a tool output index.
    pub position: usize,
    /// Whether to emit the terminal item. Completed search IDs still match
    /// a repeated result so the host can validate/store that result as before.
    pub emit: bool,
}

/// Find the first matching ID, or list unfinished searches in entry order.
pub fn anthropic_web_search_completion_plan(
    entries: &[AnthropicWebSearchEntry<'_>],
    target: Option<&str>,
) -> Result<Vec<AnthropicWebSearchChoice>, KernelError> {
    let mut indexed = entries.iter().enumerate();
    if let Some(target) = target {
        return Ok(match indexed.find(|(_, entry)| entry.id == target) {
            Some((position, entry)) => vec![AnthropicWebSearchChoice {
                position,
                emit: !entry.done,
            }],
            None => Vec::new(),
        });
    }
    Ok(indexed
        .filter(|(_, entry)| !entry.done)
        .map(|(position, _)| AnthropicWebSearchChoice {
            position,
            emit: true,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use AnthropicStreamAction::*;

    fn fact(event_type: &'static str) -> AnthropicStreamFacts<'static> {
        AnthropicStreamFacts {
            event_type: Some(event_type),
            block_present: false,
            block_type: None,
            block_name: None,
            delta_type: None,
            ignored_block: false,
            active_web_search: false,
        }
    }

    #[test]
    fn anthropic_web_search_selection_matches_first_id_and_pending_index_order() {
        let entries = [
            AnthropicWebSearchEntry {
                id: "a",
                done: true,
            },
            AnthropicWebSearchEntry {
                id: "b",
                done: false,
            },
            AnthropicWebSearchEntry {
                id: "a",
                done: false,
            },
            AnthropicWebSearchEntry {
                id: "東京🔥",
                done: false,
            },
        ];
        assert_eq!(
            anthropic_web_search_completion_plan(&entries, Some("a")),
            Ok(vec![AnthropicWebSearchChoice {
                position: 0,
                emit: false
            }]),
        );
        assert_eq!(
            anthropic_web_search_completion_plan(&entries, Some("b")),
            Ok(vec![AnthropicWebSearchChoice {
                position: 1,
                emit: true
            }]),
        );
        assert_eq!(
            anthropic_web_search_completion_plan(&entries, Some("東京🔥")),
            Ok(vec![AnthropicWebSearchChoice {
                position: 3,
                emit: true
            }]),
        );
        assert_eq!(
            anthropic_web_search_completion_plan(&entries, Some("A")),
            Ok(vec![])
        );
        assert_eq!(
            anthropic_web_search_completion_plan(&entries, None),
            Ok(vec![
                AnthropicWebSearchChoice {
                    position: 1,
                    emit: true
                },
                AnthropicWebSearchChoice {
                    position: 2,
                    emit: true
                },
                AnthropicWebSearchChoice {
                    position: 3,
                    emit: true
                },
            ])
        );
        assert_eq!(anthropic_web_search_completion_plan(&[], None), Ok(vec![]));
        assert_eq!(
            anthropic_web_search_completion_plan(&[], Some("a")),
            Ok(vec![])
        );
    }

    #[test]
    fn anthropic_sse_dispatch_preserves_block_and_delta_precedence() {
        assert_eq!(
            anthropic_stream_action(fact("message_start")),
            Ok(MessageStart)
        );
        assert_eq!(
            anthropic_stream_action(fact("message_delta")),
            Ok(MessageDelta)
        );
        assert_eq!(
            anthropic_stream_action(fact("message_stop")),
            Ok(MessageStop)
        );
        assert_eq!(anthropic_stream_action(fact("error")), Ok(Error));
        assert_eq!(
            anthropic_stream_action(fact("content_block_stop")),
            Ok(BlockStop)
        );
        assert_eq!(anthropic_stream_action(fact("ping")), Ok(Ignore));
        assert_eq!(anthropic_stream_action(fact("🚀")), Ok(Ignore));
        assert_eq!(
            anthropic_stream_action(fact("content_block_start")),
            Ok(MissingBlock)
        );
        let block = AnthropicStreamFacts {
            block_present: true,
            ..fact("content_block_start")
        };
        assert_eq!(anthropic_stream_action(block), Ok(MissingBlockType));
        for (block_type, name, expected) in [
            ("text", None, Ignore),
            ("thinking", None, Ignore),
            ("tool_use", None, StartToolUse),
            ("server_tool_use", Some("web_search"), StartWebSearch),
            ("server_tool_use", Some("Web_Search"), Ignore),
            ("web_search_tool_result", None, WebSearchResult),
            ("nonstandard", None, Ignore),
        ] {
            assert_eq!(
                anthropic_stream_action(AnthropicStreamFacts {
                    block_type: Some(block_type),
                    block_name: name,
                    ..block
                }),
                Ok(expected),
                "block={block_type} name={name:?}"
            );
        }
        let delta = fact("content_block_delta");
        assert_eq!(anthropic_stream_action(delta), Ok(MissingDeltaType));
        for (delta_type, expected) in [
            ("text_delta", DeltaText),
            ("input_json_delta", DeltaArguments),
            ("thinking_delta", DeltaThinking),
            ("signature_delta", Ignore),
            ("unknown", Ignore),
        ] {
            assert_eq!(
                anthropic_stream_action(AnthropicStreamFacts {
                    delta_type: Some(delta_type),
                    ..delta
                }),
                Ok(expected),
                "delta={delta_type}"
            );
        }
        assert_eq!(
            anthropic_stream_action(AnthropicStreamFacts {
                delta_type: Some("input_json_delta"),
                active_web_search: true,
                ..delta
            }),
            Ok(DeltaSearchInput)
        );
        assert_eq!(
            anthropic_stream_action(AnthropicStreamFacts {
                delta_type: Some("text_delta"),
                active_web_search: true,
                ..delta
            }),
            Ok(Ignore)
        );
        assert_eq!(
            anthropic_stream_action(AnthropicStreamFacts {
                ignored_block: true,
                delta_type: None,
                ..delta
            }),
            Ok(Ignore)
        );
        assert_eq!(
            anthropic_stream_action(AnthropicStreamFacts {
                ignored_block: true,
                active_web_search: true,
                delta_type: Some("input_json_delta"),
                ..delta
            }),
            Ok(Ignore)
        );
    }

    #[test]
    fn anthropic_sse_finish_reason_preserves_unknown_and_absent() {
        for (reason, expected) in [
            (None, None),
            (Some("tool_use"), Some("tool_calls")),
            (Some("max_tokens"), Some("length")),
            (Some("end_turn"), Some("stop")),
            (Some(""), Some("stop")),
            (Some("TOOL_USE"), Some("stop")),
            (Some("😺"), Some("stop")),
        ] {
            assert_eq!(anthropic_stream_finish_reason(reason), Ok(expected));
        }
    }

    #[test]
    fn anthropic_sse_data_line_preserves_first_strict_field_and_crlf() {
        for (event, expected) in [
            ("", None),
            ("event: ping\n", None),
            ("DATA: uppercase\n", None),
            ("data:missing-space\n", None),
            ("data: ", Some("")),
            ("data: \r", Some("")),
            ("event: ping\r\ndata:  雪 \r\ndata: later\n", Some(" 雪 ")),
            ("data: first\r\r\ndata: second\n", Some("first\r")),
            ("data: first\n\ndata: later\n", Some("first")),
            ("\n\n:data: ignored\n", None),
            ("event: ping\rdata: no-newline", None),
            ("data: \u{2003}🦀\r\n", Some("\u{2003}🦀")),
        ] {
            assert_eq!(anthropic_stream_data_line(event), Ok(expected), "{event:?}");
        }
    }
}
