use crate::KernelError;

const ANTHROPIC_RESPONSE_PLAN_MAX_BLOCKS: usize = 65_536;

/// Unclassified fields acquired from one Anthropic response content block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnthropicResponseBlockClassificationInput<'a> {
    pub type_name: Option<&'a str>,
    pub has_text_field: bool,
    pub has_thinking_field: bool,
    pub has_id_field: bool,
    pub has_name_field: bool,
    pub name_is_web_search: bool,
}

/// A provider-level rejection reported by Anthropic response classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnthropicResponseBlockClassificationError {
    MissingType { index: usize },
    UnsupportedType { index: usize },
    MissingText { index: usize },
    MissingToolUseId { index: usize },
    MissingToolUseName { index: usize },
    MissingServerToolId { index: usize },
    UnsupportedServerTool { index: usize },
}

/// A validated Anthropic Messages response content block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum AnthropicResponseBlockKind {
    Text = 0,
    ToolUse = 1,
    WebSearchCall = 2,
    WebSearchResult = 3,
    Thinking = 4,
}

/// Classified record for the bounded Anthropic response-content planner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnthropicResponseBlock {
    pub kind: AnthropicResponseBlockKind,
    pub has_text: bool,
}

/// An ordered output item planned from one or more response content blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum AnthropicResponsePlanKind {
    Message = 0,
    ToolUse = 1,
    WebSearchCall = 2,
    WebSearchResult = 3,
    Reasoning = 4,
}

/// A plan item contains either a text range or one source block index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnthropicResponsePlanItem {
    pub kind: AnthropicResponsePlanKind,
    pub start: usize,
    pub count: usize,
    pub input_index: usize,
}

/// Classified blocks and their ordered Responses output plan.
///
/// If `issue` is set, `blocks` contains only the valid prefix before that issue
/// and `items` is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnthropicResponsePlan {
    pub blocks: Vec<AnthropicResponseBlock>,
    pub items: Vec<AnthropicResponsePlanItem>,
    pub issue: Option<AnthropicResponseBlockClassificationError>,
}

impl TryFrom<i64> for AnthropicResponsePlanKind {
    type Error = KernelError;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        Ok(match value {
            0 => Self::Message,
            1 => Self::ToolUse,
            2 => Self::WebSearchCall,
            3 => Self::WebSearchResult,
            4 => Self::Reasoning,
            _ => return Err(KernelError::InvalidOutput),
        })
    }
}

/// Classifies Anthropic response blocks and groups consecutive text into Responses messages.
/// On a provider-level issue, the valid prefix preserves materialization error order.
pub fn plan_anthropic_response_blocks(
    input: &[AnthropicResponseBlockClassificationInput<'_>],
) -> Result<AnthropicResponsePlan, KernelError> {
    if input.len() > ANTHROPIC_RESPONSE_PLAN_MAX_BLOCKS {
        return Err(KernelError::InvalidInput);
    }

    let mut blocks = Vec::with_capacity(input.len());
    for (index, facts) in input.iter().enumerate() {
        match classify(facts, index) {
            Ok(block) => blocks.push(block),
            Err(issue) => {
                return Ok(AnthropicResponsePlan {
                    blocks,
                    items: Vec::new(),
                    issue: Some(issue),
                });
            }
        }
    }

    let mut items = Vec::new();
    let mut index = 0;
    while let Some(block) = blocks.get(index) {
        use AnthropicResponseBlockKind as Block;
        use AnthropicResponsePlanKind as Plan;

        let kind = match block.kind {
            Block::Text => {
                let count = blocks[index..]
                    .iter()
                    .take_while(|block| block.kind == Block::Text)
                    .count();
                items.push(AnthropicResponsePlanItem {
                    kind: Plan::Message,
                    start: index,
                    count,
                    input_index: 0,
                });
                index += count;
                continue;
            }
            Block::ToolUse => Some(Plan::ToolUse),
            Block::WebSearchCall => Some(Plan::WebSearchCall),
            Block::WebSearchResult => Some(Plan::WebSearchResult),
            Block::Thinking if block.has_text => Some(Plan::Reasoning),
            Block::Thinking => None,
        };
        if let Some(kind) = kind {
            items.push(AnthropicResponsePlanItem {
                kind,
                start: 0,
                count: 0,
                input_index: index,
            });
        }
        index += 1;
    }

    Ok(AnthropicResponsePlan {
        blocks,
        items,
        issue: None,
    })
}

fn classify(
    facts: &AnthropicResponseBlockClassificationInput<'_>,
    index: usize,
) -> Result<AnthropicResponseBlock, AnthropicResponseBlockClassificationError> {
    use AnthropicResponseBlockClassificationError as Error;
    use AnthropicResponseBlockKind as Block;

    let (kind, has_text) = match facts.type_name {
        None => return Err(Error::MissingType { index }),
        Some("text") if !facts.has_text_field => return Err(Error::MissingText { index }),
        Some("text") => (Block::Text, true),
        Some("tool_use") if !facts.has_id_field => {
            return Err(Error::MissingToolUseId { index });
        }
        Some("tool_use") if !facts.has_name_field => {
            return Err(Error::MissingToolUseName { index });
        }
        Some("tool_use") => (Block::ToolUse, false),
        Some("server_tool_use") if !facts.has_id_field => {
            return Err(Error::MissingServerToolId { index });
        }
        Some("server_tool_use") if !facts.name_is_web_search => {
            return Err(Error::UnsupportedServerTool { index });
        }
        Some("server_tool_use") => (Block::WebSearchCall, false),
        Some("web_search_tool_result") => (Block::WebSearchResult, false),
        Some("thinking") => (Block::Thinking, facts.has_thinking_field),
        Some(_) => return Err(Error::UnsupportedType { index }),
    };
    Ok(AnthropicResponseBlock { kind, has_text })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(type_name: &'static str) -> AnthropicResponseBlockClassificationInput<'static> {
        AnthropicResponseBlockClassificationInput {
            type_name: Some(type_name),
            has_text_field: true,
            has_thinking_field: false,
            has_id_field: true,
            has_name_field: true,
            name_is_web_search: true,
        }
    }

    #[test]
    fn planning_keeps_block_limit_and_flushes_text_around_empty_thinking() {
        let input = vec![facts("text"); ANTHROPIC_RESPONSE_PLAN_MAX_BLOCKS];
        let plan = plan_anthropic_response_blocks(&input).unwrap();
        assert_eq!(plan.blocks.len(), ANTHROPIC_RESPONSE_PLAN_MAX_BLOCKS);
        assert_eq!(
            plan.items.as_slice(),
            &[AnthropicResponsePlanItem {
                kind: AnthropicResponsePlanKind::Message,
                start: 0,
                count: ANTHROPIC_RESPONSE_PLAN_MAX_BLOCKS,
                input_index: 0,
            }]
        );

        let mut too_many = input;
        too_many.push(facts("text"));
        assert_eq!(
            plan_anthropic_response_blocks(&too_many),
            Err(KernelError::InvalidInput)
        );

        let short = [facts("text"), facts("thinking"), facts("text")];
        let plan = plan_anthropic_response_blocks(&short).unwrap();
        assert_eq!(
            plan.items.as_slice(),
            &[
                AnthropicResponsePlanItem {
                    kind: AnthropicResponsePlanKind::Message,
                    start: 0,
                    count: 1,
                    input_index: 0,
                },
                AnthropicResponsePlanItem {
                    kind: AnthropicResponsePlanKind::Message,
                    start: 2,
                    count: 1,
                    input_index: 0,
                },
            ]
        );
    }

    #[test]
    fn classification_returns_valid_prefix_and_first_issue_without_items() {
        let bad_tool = AnthropicResponseBlockClassificationInput {
            has_id_field: false,
            has_name_field: false,
            ..facts("tool_use")
        };
        let fixture = [facts("text"), bad_tool, facts("unknown")];
        let plan = plan_anthropic_response_blocks(&fixture).unwrap();
        assert_eq!(
            plan,
            AnthropicResponsePlan {
                blocks: vec![AnthropicResponseBlock {
                    kind: AnthropicResponseBlockKind::Text,
                    has_text: true,
                }],
                items: Vec::new(),
                issue: Some(
                    AnthropicResponseBlockClassificationError::MissingToolUseId { index: 1 }
                ),
            }
        );
    }
}
