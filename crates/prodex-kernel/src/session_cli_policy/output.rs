use crate::KernelError;

/// Facts from one already-parsed transcript event used to admit it to an output page.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionPromptWriteOutputEventInput {
    pub visible: bool,
    pub cursor_index: usize,
    pub start_index: usize,
    pub event_count: usize,
    pub limit: usize,
    pub total_text_bytes: usize,
    pub event_text_bytes: usize,
    pub total_text_limit: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionPromptWriteOutputEventAction {
    Ignore,
    AdvanceCursor,
    Include,
    Limit,
    TextLimit,
}

/// Decide whether one parsed output event advances, stops, or enters the page.
pub fn output_event_plan(
    input: SessionPromptWriteOutputEventInput,
) -> Result<SessionPromptWriteOutputEventAction, KernelError> {
    if [
        input.cursor_index,
        input.start_index,
        input.event_count,
        input.limit,
        input.total_text_bytes,
        input.event_text_bytes,
        input.total_text_limit,
    ]
    .into_iter()
    .any(|value| i64::try_from(value).is_err())
    {
        return Err(KernelError::InvalidInput);
    }
    Ok(if !input.visible {
        SessionPromptWriteOutputEventAction::Ignore
    } else if input.cursor_index < input.start_index {
        SessionPromptWriteOutputEventAction::AdvanceCursor
    } else if input.event_count >= input.limit {
        SessionPromptWriteOutputEventAction::Limit
    } else if input.total_text_bytes > input.total_text_limit
        || input.event_text_bytes > input.total_text_limit - input.total_text_bytes
    {
        SessionPromptWriteOutputEventAction::TextLimit
    } else {
        SessionPromptWriteOutputEventAction::Include
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_event_plan_preserves_cursor_and_budget_boundaries() {
        assert_eq!(
            output_event_plan(SessionPromptWriteOutputEventInput {
                visible: false,
                cursor_index: 0,
                start_index: 0,
                event_count: 0,
                limit: 1,
                total_text_bytes: 0,
                event_text_bytes: 4,
                total_text_limit: 8,
            }),
            Ok(SessionPromptWriteOutputEventAction::Ignore)
        );
        assert_eq!(
            output_event_plan(SessionPromptWriteOutputEventInput {
                visible: true,
                cursor_index: 0,
                start_index: 1,
                event_count: 0,
                limit: 1,
                total_text_bytes: 0,
                event_text_bytes: 4,
                total_text_limit: 8,
            }),
            Ok(SessionPromptWriteOutputEventAction::AdvanceCursor)
        );
        assert_eq!(
            output_event_plan(SessionPromptWriteOutputEventInput {
                visible: true,
                cursor_index: 1,
                start_index: 0,
                event_count: 1,
                limit: 1,
                total_text_bytes: 0,
                event_text_bytes: 4,
                total_text_limit: 8,
            }),
            Ok(SessionPromptWriteOutputEventAction::Limit)
        );
        assert_eq!(
            output_event_plan(SessionPromptWriteOutputEventInput {
                visible: true,
                cursor_index: 0,
                start_index: 0,
                event_count: 0,
                limit: 1,
                total_text_bytes: 8,
                event_text_bytes: 1,
                total_text_limit: 8,
            }),
            Ok(SessionPromptWriteOutputEventAction::TextLimit)
        );
        assert_eq!(
            output_event_plan(SessionPromptWriteOutputEventInput {
                visible: true,
                cursor_index: 0,
                start_index: 0,
                event_count: 0,
                limit: 1,
                total_text_bytes: 3,
                event_text_bytes: 4,
                total_text_limit: 8,
            }),
            Ok(SessionPromptWriteOutputEventAction::Include)
        );
    }

    #[test]
    fn output_event_plan_rejects_out_of_range_counts_even_when_invisible() {
        assert_eq!(
            output_event_plan(SessionPromptWriteOutputEventInput {
                visible: false,
                cursor_index: usize::MAX,
                start_index: 0,
                event_count: 0,
                limit: 1,
                total_text_bytes: 0,
                event_text_bytes: 4,
                total_text_limit: 8,
            }),
            Err(KernelError::InvalidInput),
        );
    }
}
