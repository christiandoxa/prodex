//! Gemini stream lifecycle and response-part policies.

use crate::MojoError;

pub const GEMINI_RESPONSE_STATE_ABI_VERSION: i64 = 1;
pub const GEMINI_RESPONSE_PART_BATCH_MAX: usize = 65_536;

const ACTION_REASONING: u8 = 1;
const ACTION_VISIBLE_TEXT: u8 = 2;
const ACTION_SPECIAL_TEXT: u8 = 4;
const ACTION_MEDIA: u8 = 8;
const ACTION_NATIVE: u8 = 16;
const ACTION_IMAGE: u8 = 32;
const ACTION_FUNCTION: u8 = 64;
const ACTION_FLUSH_PENDING: u8 = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeminiResponsePartInput {
    pub has_text: bool,
    pub is_thought: bool,
    pub has_visible_text: bool,
    pub has_special_text: bool,
    pub has_media: bool,
    pub has_video_metadata: bool,
    pub has_image_generation: bool,
    pub has_function_call: bool,
    pub command_output_only: bool,
    pub forced_output: bool,
    pub internal_instruction_echo: bool,
    pub suppress_visible_text: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeminiCompletionGuardrailAction {
    None,
    EmptyResponse,
    ToolIntentWithoutCall,
    NonActionableWait,
    UnverifiedSuccess,
}

pub fn plan_gemini_once_event(
    already_emitted: bool,
    content_present: bool,
    requires_content: bool,
) -> Result<bool, MojoError> {
    Ok(!already_emitted && (!requires_content || content_present))
}

#[allow(clippy::too_many_arguments)]
pub fn plan_gemini_completion_guardrail(
    output_is_empty: bool,
    reasoning_is_empty: bool,
    tool_calls_empty: bool,
    tool_intent_present: bool,
    wait_or_poll_present: bool,
    unverified_success: bool,
) -> Result<GeminiCompletionGuardrailAction, MojoError> {
    use GeminiCompletionGuardrailAction::*;
    Ok(if output_is_empty && reasoning_is_empty {
        EmptyResponse
    } else if tool_calls_empty && tool_intent_present {
        ToolIntentWithoutCall
    } else if tool_calls_empty && wait_or_poll_present {
        NonActionableWait
    } else if tool_calls_empty && unverified_success {
        UnverifiedSuccess
    } else {
        None
    })
}

pub fn plan_gemini_response_part(input: GeminiResponsePartInput) -> Result<u8, MojoError> {
    Ok(response_part_actions(input))
}

fn response_part_actions(input: GeminiResponsePartInput) -> u8 {
    let mut actions = 0;
    if input.has_text && input.is_thought {
        actions |= ACTION_REASONING;
    } else if input.has_visible_text
        && !input.command_output_only
        && !input.forced_output
        && !input.internal_instruction_echo
        && !input.suppress_visible_text
    {
        actions |= ACTION_VISIBLE_TEXT;
    }
    if input.has_special_text && !input.command_output_only && !input.forced_output {
        actions |= ACTION_SPECIAL_TEXT;
    }
    if input.has_media {
        actions |= ACTION_MEDIA | ACTION_NATIVE;
    }
    if input.has_video_metadata {
        actions |= ACTION_NATIVE;
    }
    if input.has_image_generation {
        actions |= ACTION_IMAGE;
    }
    if input.has_function_call && !input.forced_output {
        actions |= ACTION_FUNCTION | ACTION_FLUSH_PENDING;
    }
    actions
}

/// The ordered actions for a complete buffered Gemini response-part batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiResponsePartsPlan {
    pub actions: Vec<u8>,
    pub function_call_flags: String,
    pub append_grounding: bool,
    pub append_citations: bool,
}

/// Plans response-part actions and the grounding and citation tail in input order.
pub fn plan_gemini_response_parts(
    inputs: &[GeminiResponsePartInput],
    grounding_present: bool,
    citations_present: bool,
) -> Result<GeminiResponsePartsPlan, MojoError> {
    if inputs.len() > GEMINI_RESPONSE_PART_BATCH_MAX {
        return Err(MojoError::InvalidInput);
    }
    let mut actions = Vec::with_capacity(inputs.len());
    let mut function_call_flags = String::with_capacity(inputs.len());
    for input in inputs {
        actions.push(response_part_actions(*input));
        function_call_flags.push(if input.has_function_call { '1' } else { '0' });
    }
    Ok(GeminiResponsePartsPlan {
        actions,
        function_call_flags,
        append_grounding: grounding_present,
        append_citations: citations_present,
    })
}
